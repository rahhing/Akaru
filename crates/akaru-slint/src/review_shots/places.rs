use super::*;
use crate::{Navigation, navigation::Place};

#[test]
fn every_link_in_the_interface_is_known_to_the_router() {
    let (pump, ui, _context) = review_window(1440, 900);
    let ids = ui.global::<Ids>();
    let links = ui.global::<Navigation>();

    for height in [900, 520] {
        ui.window().set_size(PhysicalSize::new(1440, height));
        pump.step();

        for (name, items) in [
            ("places", links.get_places()),
            ("others", links.get_others()),
            ("tools", links.get_tools()),
            ("rail top", ui.get_rail_top()),
            ("rail bottom", ui.get_rail_bottom()),
        ] {
            let unknown: Vec<_> = items
                .iter()
                .map(|item| item.key)
                .filter(|key| *key != ids.get_more() && *key != ids.get_avatar())
                .filter(|key| Place::from_key(*key).is_none())
                .collect();

            assert_ne!(items.row_count(), 0, "{name}");
            assert!(unknown.is_empty(), "{name}: {unknown:?}");
        }
    }
}
