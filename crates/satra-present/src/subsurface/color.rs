use parking_lot::Mutex;
use wayland_client::{
    Connection, Dispatch, EventQueue, QueueHandle, WEnum, delegate_noop, globals::GlobalList,
    protocol::wl_surface::WlSurface,
};
use wayland_protocols::wp::color_management::v1::client::{
    wp_color_management_surface_feedback_v1::{self, WpColorManagementSurfaceFeedbackV1},
    wp_color_management_surface_v1::WpColorManagementSurfaceV1,
    wp_color_manager_v1::{
        self, Feature, Primaries, RenderIntent, TransferFunction, WpColorManagerV1,
    },
    wp_image_description_creator_params_v1::WpImageDescriptionCreatorParamsV1,
    wp_image_description_info_v1::{self, WpImageDescriptionInfoV1},
    wp_image_description_v1::{self, WpImageDescriptionV1},
};

use crate::subsurface::{SubsurfaceError, protocol::QueueState};

#[derive(Default)]
pub(super) struct ColorEvents {
    parametric: bool,
    bt2020: bool,
    pq: bool,
    refresh_preferred: bool,
    preferred_generation: u64,
    pub(super) hdr_description: Option<WpImageDescriptionV1>,
    pub(super) preferred_peak: Option<u32>,
}

impl Drop for ColorEvents {
    fn drop(&mut self) {
        if let Some(description) = &self.hdr_description {
            description.destroy();
        }
    }
}

pub(super) struct ColorSurface {
    surface: WpColorManagementSurfaceV1,
    feedback: WpColorManagementSurfaceFeedbackV1,
}

impl ColorSurface {
    pub(super) fn create(
        globals: &GlobalList,
        queue: &mut EventQueue<QueueState>,
        state: &mut QueueState,
        child: &WlSurface,
        parent: &WlSurface,
    ) -> Result<Option<Self>, SubsurfaceError> {
        let qh = queue.handle();
        let Ok(manager) = globals.bind::<WpColorManagerV1, _, _>(&qh, 1..=3, ()) else {
            return Ok(None);
        };

        let result = (|| {
            queue.roundtrip(state).map_err(SubsurfaceError::Dispatch)?;

            let caps = &state.color;

            if !(caps.parametric && caps.bt2020 && caps.pq) {
                return Ok(None);
            }

            let params = manager.create_parametric_creator(&qh, ());

            params.set_primaries_named(Primaries::Bt2020);
            params.set_tf_named(TransferFunction::St2084Pq);
            params.create(&qh, Description::Hdr10);

            let surface = manager.get_surface(child, &qh, ());
            let feedback = manager.get_surface_feedback(parent, &qh, ());

            state.color.refresh_preferred = true;
            Ok(Some(Self { surface, feedback }))
        })();

        manager.destroy();
        result
    }

    pub(super) fn request_preferred(&self, state: &mut ColorEvents, qh: &QueueHandle<QueueState>) {
        if std::mem::take(&mut state.refresh_preferred) {
            state.preferred_generation += 1;
            self.feedback
                .get_preferred_parametric(qh, Description::Preferred(state.preferred_generation));
        }
    }

    pub(super) fn apply(&self, description: Option<&WpImageDescriptionV1>) {
        if let Some(description) = description {
            self.surface
                .set_image_description(description, RenderIntent::Perceptual);
        } else {
            self.surface.unset_image_description();
        }
    }
}

impl Drop for ColorSurface {
    fn drop(&mut self) {
        self.feedback.destroy();
        self.surface.destroy();
    }
}

impl Dispatch<WpColorManagerV1, ()> for QueueState {
    fn event(
        state: &mut Self,
        _: &WpColorManagerV1,
        event: wp_color_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wp_color_manager_v1::Event::SupportedFeature {
                feature: WEnum::Value(Feature::Parametric),
            } => {
                state.color.parametric = true;
            }
            wp_color_manager_v1::Event::SupportedPrimariesNamed {
                primaries: WEnum::Value(Primaries::Bt2020),
            } => {
                state.color.bt2020 = true;
            }
            wp_color_manager_v1::Event::SupportedTfNamed {
                tf: WEnum::Value(TransferFunction::St2084Pq),
            } => {
                state.color.pq = true;
            }
            _ => {}
        }
    }
}

delegate_noop!(QueueState: ignore WpColorManagementSurfaceV1);
delegate_noop!(QueueState: ignore WpImageDescriptionCreatorParamsV1);

impl Dispatch<WpColorManagementSurfaceFeedbackV1, ()> for QueueState {
    fn event(
        state: &mut Self,
        _: &WpColorManagementSurfaceFeedbackV1,
        event: wp_color_management_surface_feedback_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if matches!(
            event,
            wp_color_management_surface_feedback_v1::Event::PreferredChanged { .. }
                | wp_color_management_surface_feedback_v1::Event::PreferredChanged2 { .. }
        ) {
            state.color.refresh_preferred = true;
        }
    }
}

enum Description {
    Hdr10,
    Preferred(u64),
}

impl Dispatch<WpImageDescriptionV1, Description> for QueueState {
    fn event(
        state: &mut Self,
        proxy: &WpImageDescriptionV1,
        event: wp_image_description_v1::Event,
        description: &Description,
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        match (description, event) {
            (
                Description::Hdr10,
                wp_image_description_v1::Event::Ready { .. }
                | wp_image_description_v1::Event::Ready2 { .. },
            ) => {
                state.color.hdr_description = Some(proxy.clone());
            }
            (
                Description::Preferred(generation),
                wp_image_description_v1::Event::Ready { .. }
                | wp_image_description_v1::Event::Ready2 { .. },
            ) => {
                if *generation == state.color.preferred_generation {
                    proxy.get_information(qh, Mutex::new(PreferredInfo::new(*generation)));
                }
                proxy.destroy();
            }
            (Description::Preferred(generation), wp_image_description_v1::Event::Failed { .. }) => {
                if *generation == state.color.preferred_generation {
                    state.color.preferred_peak = None;
                }
                proxy.destroy();
            }
            (Description::Hdr10, wp_image_description_v1::Event::Failed { .. }) => proxy.destroy(),
            _ => {}
        }
    }
}

struct PreferredInfo {
    generation: u64,
    transfer: Option<TransferFunction>,
    reference: Option<u32>,
    peak: Option<u32>,
    target_peak: Option<u32>,
}

impl PreferredInfo {
    fn new(generation: u64) -> Self {
        Self {
            generation,
            transfer: None,
            reference: None,
            peak: None,
            target_peak: None,
        }
    }

    fn hdr_peak(&self) -> Option<u32> {
        let peak = self.target_peak.or(self.peak)?;
        let hdr = match self.transfer {
            Some(TransferFunction::St2084Pq | TransferFunction::Hlg) => true,
            Some(TransferFunction::ExtLinear | TransferFunction::ExtSrgb) => {
                self.reference.is_some_and(|reference| peak > reference)
            }
            _ => false,
        };

        hdr.then_some(peak)
    }
}

impl Dispatch<WpImageDescriptionInfoV1, Mutex<PreferredInfo>> for QueueState {
    fn event(
        state: &mut Self,
        _: &WpImageDescriptionInfoV1,
        event: wp_image_description_info_v1::Event,
        info: &Mutex<PreferredInfo>,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let mut info = info.lock();
        match event {
            wp_image_description_info_v1::Event::TfNamed {
                tf: WEnum::Value(transfer),
            } => info.transfer = Some(transfer),
            wp_image_description_info_v1::Event::Luminances {
                max_lum,
                reference_lum,
                ..
            } => {
                info.reference = Some(reference_lum);
                info.peak = Some(max_lum);
            }
            wp_image_description_info_v1::Event::TargetLuminance { max_lum, .. } => {
                info.target_peak = Some(max_lum)
            }
            wp_image_description_info_v1::Event::Done
                if info.generation == state.color.preferred_generation =>
            {
                state.color.preferred_peak = info.hdr_peak();
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use wayland_protocols::wp::color_management::v1::client::wp_color_manager_v1::TransferFunction;

    use super::PreferredInfo;

    #[test]
    fn preferred_pq_description_requires_a_peak_and_rejects_sdr_transfer() {
        let mut info = PreferredInfo::new(1);

        assert_eq!(info.hdr_peak(), None);

        info.transfer = Some(TransferFunction::St2084Pq);

        assert_eq!(info.hdr_peak(), None);

        info.peak = Some(1000);
        info.target_peak = Some(600);

        assert_eq!(info.hdr_peak(), Some(600));

        info.target_peak = None;

        assert_eq!(info.hdr_peak(), Some(1000));

        info.transfer = Some(TransferFunction::Srgb);

        assert_eq!(info.hdr_peak(), None);
    }
}
