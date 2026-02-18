use strum::{EnumString, IntoStaticStr};

use crate::{CursorShape, ResolvedCursor};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, EnumString, IntoStaticStr)]
pub enum CursorShapeLinux {
    Default,
    Pointer,
    Text,
    Crosshair,
    Wait,
    Progress,
    NotAllowed,
    ContextMenu,
    Help,
    Grab,
    Grabbing,
    Move,
    ColResize,
    RowResize,
    NResize,
    EResize,
    SResize,
    WResize,
    NeResize,
    NwResize,
    SeResize,
    SwResize,
    EwResize,
    NsResize,
    NeswResize,
    NwseResize,
    ZoomIn,
    ZoomOut,
    Copy,
    Alias,
    VerticalText,
}

impl CursorShapeLinux {
    pub fn resolve(&self) -> Option<ResolvedCursor> {
        Some(match self {
            Self::Default => ResolvedCursor {
                raw: include_str!("../assets/mac/tahoe/default.svg"),
                hotspot: (0.320, 0.192),
            },
            Self::Pointer => ResolvedCursor {
                raw: include_str!("../assets/mac/tahoe/pointer.svg"),
                hotspot: (0.425, 0.167),
            },
            Self::Text => ResolvedCursor {
                raw: include_str!("../assets/mac/tahoe/text.svg"),
                hotspot: (0.493, 0.464),
            },
            Self::Crosshair => ResolvedCursor {
                raw: include_str!("../assets/mac/tahoe/crosshair.svg"),
                hotspot: (0.52, 0.51),
            },
            Self::Wait => ResolvedCursor {
                raw: include_str!("../assets/windows/wait.svg"),
                hotspot: (0.5, 0.52),
            },
            Self::Progress => ResolvedCursor {
                raw: include_str!("../assets/windows/appstarting.svg"),
                hotspot: (0.055, 0.368),
            },
            Self::NotAllowed => ResolvedCursor {
                raw: include_str!("../assets/mac/operation_not_allowed.svg"),
                hotspot: (0.24, 0.1),
            },
            Self::ContextMenu => ResolvedCursor {
                raw: include_str!("../assets/mac/tahoe/context-menu.svg"),
                hotspot: (0.495, 0.352),
            },
            Self::Help => ResolvedCursor {
                raw: include_str!("../assets/windows/idchelp.svg"),
                hotspot: (0.056, 0.127),
            },
            Self::Grab => ResolvedCursor {
                raw: include_str!("../assets/mac/tahoe/grab.svg"),
                hotspot: (0.543, 0.515),
            },
            Self::Grabbing => ResolvedCursor {
                raw: include_str!("../assets/mac/tahoe/grabbing.svg"),
                hotspot: (0.539, 0.498),
            },
            Self::Move => ResolvedCursor {
                raw: include_str!("../assets/windows/sizeall.svg"),
                hotspot: (0.5, 0.5),
            },
            Self::ColResize | Self::EwResize => ResolvedCursor {
                raw: include_str!("../assets/mac/tahoe/resize-ew.svg"),
                hotspot: (0.5, 0.5),
            },
            Self::RowResize | Self::NsResize => ResolvedCursor {
                raw: include_str!("../assets/mac/tahoe/resize-ns.svg"),
                hotspot: (0.5, 0.5),
            },
            Self::NResize => ResolvedCursor {
                raw: include_str!("../assets/mac/tahoe/resize-n.svg"),
                hotspot: (0.5, 0.5),
            },
            Self::EResize => ResolvedCursor {
                raw: include_str!("../assets/mac/tahoe/resize-e.svg"),
                hotspot: (0.5, 0.5),
            },
            Self::SResize => ResolvedCursor {
                raw: include_str!("../assets/mac/tahoe/resize-s.svg"),
                hotspot: (0.5, 0.5),
            },
            Self::WResize => ResolvedCursor {
                raw: include_str!("../assets/mac/tahoe/resize-w.svg"),
                hotspot: (0.5, 0.5),
            },
            Self::NeResize | Self::SwResize | Self::NeswResize => ResolvedCursor {
                raw: include_str!("../assets/windows/size-nesw.svg"),
                hotspot: (0.5, 0.5),
            },
            Self::NwResize | Self::SeResize | Self::NwseResize => ResolvedCursor {
                raw: include_str!("../assets/windows/idcsizenwse.svg"),
                hotspot: (0.5, 0.5),
            },
            Self::ZoomIn => ResolvedCursor {
                raw: include_str!("../assets/mac/tahoe/zoom-in.svg"),
                hotspot: (0.549, 0.550),
            },
            Self::ZoomOut => ResolvedCursor {
                raw: include_str!("../assets/mac/tahoe/zoom-out.svg"),
                hotspot: (0.551, 0.552),
            },
            Self::Copy => ResolvedCursor {
                raw: include_str!("../assets/mac/drag_copy.svg"),
                hotspot: (0.255, 0.1),
            },
            Self::Alias => ResolvedCursor {
                raw: include_str!("../assets/mac/drag_link.svg"),
                hotspot: (0.621, 0.309),
            },
            Self::VerticalText => ResolvedCursor {
                raw: include_str!("../assets/mac/ibeam_vertical.svg"),
                hotspot: (0.51, 0.49),
            },
        })
    }

    pub fn from_x11_cursor_name(name: &str) -> Option<Self> {
        Some(match name {
            "default" | "left_ptr" | "arrow" | "top_left_arrow" => Self::Default,
            "pointer" | "pointing_hand" | "hand1" | "hand2" => Self::Pointer,
            "text" | "xterm" | "ibeam" => Self::Text,
            "crosshair" | "cross" | "tcross" => Self::Crosshair,
            "wait" | "watch" => Self::Wait,
            "progress" | "left_ptr_watch" => Self::Progress,
            "not-allowed" | "crossed_circle" | "forbidden" | "no-drop" => Self::NotAllowed,
            "context-menu" => Self::ContextMenu,
            "help" | "question_arrow" | "whats_this" => Self::Help,
            "grab" | "openhand" | "hand" => Self::Grab,
            "grabbing" | "closedhand" | "dnd-move" | "dnd-none" => Self::Grabbing,
            "move" | "fleur" | "size_all" => Self::Move,
            "col-resize" | "split_h" | "sb_h_double_arrow" => Self::ColResize,
            "row-resize" | "split_v" | "sb_v_double_arrow" => Self::RowResize,
            "n-resize" | "top_side" | "sb_up_arrow" => Self::NResize,
            "e-resize" | "right_side" | "sb_right_arrow" => Self::EResize,
            "s-resize" | "bottom_side" | "sb_down_arrow" => Self::SResize,
            "w-resize" | "left_side" | "sb_left_arrow" => Self::WResize,
            "ne-resize" | "top_right_corner" => Self::NeResize,
            "nw-resize" | "top_left_corner" => Self::NwResize,
            "se-resize" | "bottom_right_corner" => Self::SeResize,
            "sw-resize" | "bottom_left_corner" => Self::SwResize,
            "ew-resize" | "size_hor" => Self::EwResize,
            "ns-resize" | "size_ver" => Self::NsResize,
            "nesw-resize" | "size_bdiag" | "fd_double_arrow" => Self::NeswResize,
            "nwse-resize" | "size_fdiag" | "bd_double_arrow" => Self::NwseResize,
            "zoom-in" => Self::ZoomIn,
            "zoom-out" => Self::ZoomOut,
            "copy" | "dnd-copy" => Self::Copy,
            "alias" | "dnd-link" | "link" => Self::Alias,
            "vertical-text" => Self::VerticalText,
            _ => return None,
        })
    }
}

impl From<CursorShapeLinux> for CursorShape {
    fn from(value: CursorShapeLinux) -> Self {
        CursorShape::Linux(value)
    }
}
