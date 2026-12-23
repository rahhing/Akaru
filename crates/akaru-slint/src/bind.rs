macro_rules! bind {
    ($weak:expr, $data:ident.$signal:ident, |$this:ident $(, $arg:ident)*| $body:expr) => {{
        let weak = $weak.clone();

        $data.$signal(move |$($arg),*| {
            if let Some($this) = weak.upgrade() {
                $body;
            }
        });
    }};
}

macro_rules! bind_ui {
    ($weak:expr, $data:ident.$signal:ident, |$this:ident, $ui:ident $(, $arg:ident)*| $body:expr) => {{
        let weak = $weak.clone();

        $data.$signal(move |$($arg),*| {
            if let Some($this) = weak.upgrade()
                && let Some($ui) = $this.ctx.ui.upgrade()
            {
                $body;
            }
        });
    }};
}

pub(crate) use bind;
pub(crate) use bind_ui;
