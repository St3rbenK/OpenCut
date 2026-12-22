use gpui::{
    App, ClickEvent, ElementId, FontWeight, Hsla, IntoElement, MouseButton, RenderOnce, SharedString,
    Window, div, prelude::*, px, transparent_black,
};

use super::{Tooltip, icon_view};
use crate::assets::Icon;
use crate::theme::ActiveTheme;

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum ButtonVariant {
    #[default]
    Default,
    Outline,
    Secondary,
    Ghost,
    Destructive,
    Link,
}
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum ButtonSize {
    #[default]
    Default,
    XSmall,
    Small,
    Large,
    Icon,
    IconXSmall,
    IconSmall,
    IconLarge,
}

impl ButtonSize {
    fn height(self) -> f32 {
        match self {
            Self::XSmall | Self::IconXSmall => 22.0,
            Self::Small | Self::IconSmall => 26.0,
            Self::Default | Self::Icon => 30.0,
            Self::Large | Self::IconLarge => 36.0,
        }
    }

    fn horizontal_padding(self) -> f32 {
        match self {
            Self::XSmall => 8.0,
            Self::Small | Self::Default => 10.0,
            Self::Large => 16.0,
            Self::Icon | Self::IconXSmall | Self::IconSmall | Self::IconLarge => 0.0,
        }
    }

    fn is_icon(self) -> bool {
        matches!(
            self,
            Self::Icon | Self::IconXSmall | Self::IconSmall | Self::IconLarge
        )
    }
}

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

#[derive(IntoElement)]
pub(crate) struct Button {
    id: ElementId,
    label: SharedString,
    icon: Option<Icon>,
    icon_color: Option<Hsla>,
    tooltip: Option<(SharedString, Option<SharedString>)>,
    selected: bool,
    variant: ButtonVariant,
    size: ButtonSize,
    disabled: bool,
    full_width: bool,
    on_click: Option<ClickHandler>,
}

impl Button {
    pub(crate) fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            icon: None,
            icon_color: None,
            tooltip: None,
            selected: false,
            variant: ButtonVariant::default(),
            size: ButtonSize::default(),
            disabled: false,
            full_width: false,
            on_click: None,
        }
    }

    /// A button that is only an icon; `name` says what it does on hover.
    pub(crate) fn icon(id: impl Into<ElementId>, icon: Icon, name: impl Into<SharedString>) -> Self {
        Self::new(id, "")
            .with_icon(icon)
            .tooltip(name)
            .size(ButtonSize::Icon)
            .variant(ButtonVariant::Ghost)
    }

    /// Puts an icon before the label.
    pub(crate) fn with_icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    #[allow(dead_code)]
    pub(crate) fn icon_color(mut self, color: Hsla) -> Self {
        self.icon_color = Some(color);
        self
    }

    pub(crate) fn tooltip(mut self, text: impl Into<SharedString>) -> Self {
        self.tooltip = Some((text.into(), None));
        self
    }

    /// The keys that do the same, shown in the tooltip.
    pub(crate) fn keys(mut self, keys: impl Into<SharedString>) -> Self {
        if let Some((_, shown)) = &mut self.tooltip {
            *shown = Some(keys.into());
        }
        self
    }

    /// Stays lit, for something that is on.
    #[allow(dead_code)]
    pub(crate) fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    pub(crate) fn variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    pub(crate) fn size(mut self, size: ButtonSize) -> Self {
        self.size = size;
        self
    }

    #[allow(dead_code)]
    pub(crate) fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    #[allow(dead_code)]
    pub(crate) fn full_width(mut self) -> Self {
        self.full_width = true;
        self
    }

    pub(crate) fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for Button {
    fn render(self, window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let theme = window.theme();
        let colors = theme.colors;
        let transparent = transparent_black();

        let (background, foreground, border, hover, active) = match self.variant {
            ButtonVariant::Default => (
                colors.primary,
                colors.primary_foreground,
                transparent,
                colors.primary.opacity(0.8),
                colors.primary.opacity(0.7),
            ),
            ButtonVariant::Outline => (
                transparent,
                colors.foreground,
                colors.border,
                colors.input.opacity(0.5),
                colors.input,
            ),
            ButtonVariant::Secondary => (
                colors.secondary,
                colors.secondary_foreground,
                transparent,
                colors.secondary.opacity(0.8),
                colors.secondary.opacity(0.65),
            ),
            ButtonVariant::Ghost => (
                transparent,
                colors.foreground,
                transparent,
                colors.muted,
                colors.muted.opacity(0.75),
            ),
            ButtonVariant::Destructive => (
                colors.destructive.opacity(0.1),
                colors.destructive,
                transparent,
                colors.destructive.opacity(0.2),
                colors.destructive.opacity(0.3),
            ),
            ButtonVariant::Link => (
                transparent,
                colors.primary,
                transparent,
                transparent,
                transparent,
            ),
        };

        let (background, foreground, hover) = if self.selected {
            (colors.primary.opacity(0.18), colors.primary, colors.primary.opacity(0.26))
        } else {
            (background, foreground, hover)
        };
        let icon_size = match self.size {
            ButtonSize::XSmall | ButtonSize::IconXSmall => 12.0,
            ButtonSize::Large | ButtonSize::IconLarge => 18.0,
            _ => 15.0,
        };
        let height = px(self.size.height());
        let mut button = div()
            .id(self.id)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .h(height)
            .when(self.size.is_icon(), |this| this.w(height))
            .when(!self.size.is_icon(), |this| {
                this.px(px(self.size.horizontal_padding()))
            })
            .when(self.full_width, |this| this.w_full())
            .rounded(theme.radius)
            .border_1()
            .border_color(border)
            .bg(background)
            .text_color(foreground)
            .text_xs()
            .font_weight(FontWeight::MEDIUM)
            .whitespace_nowrap()
            .tab_index(0)
            .focus(|style| style.border_color(colors.ring))
            .gap(px(6.0))
            .when_some(self.icon, |this, icon| {
                this.child(icon_view(icon, icon_size, self.icon_color.unwrap_or(foreground)))
            })
            .when(!self.label.is_empty(), |this| this.child(self.label));
        if let Some((text, keys)) = self.tooltip {
            button = button.tooltip(move |_, cx| Tooltip::view(text.clone(), keys.clone(), cx));
        }

        if self.disabled {
            button = button.opacity(0.5).cursor_not_allowed();
        } else {
            button = button
                .cursor_pointer()
                .hover(move |style| {
                    let style = style.bg(hover);
                    if self.variant == ButtonVariant::Link {
                        style.underline()
                    } else {
                        style
                    }
                })
                .active(move |style| style.bg(active))
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .when_some(self.on_click, |this, handler| {
                    this.on_click(move |event, window, cx| {
                        cx.stop_propagation();
                        handler(event, window, cx);
                    })
                });
        }

        button
    }
}
