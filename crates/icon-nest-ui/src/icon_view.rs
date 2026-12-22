use icon_nest_domain::{DesktopItem, ItemCapabilities, ItemId};
use icon_nest_platform::IconBitmap;

/// Maximum characters per line before ellipsis; views may additionally clip.
pub const MAX_LABEL_CHARS_PER_LINE: usize = 10;

/// Visual model for one desktop icon.
#[derive(Debug, Clone)]
pub struct IconViewModel {
    pub item_id: ItemId,
    pub label: String,
    pub tooltip: String,
    pub label_lines: [String; 2],
    pub item_type: icon_nest_domain::ItemType,
    pub capabilities: ItemCapabilities,
    pub icon_key: String,
    pub bitmap: Option<IconBitmap>,
    pub selected: bool,
    pub hovered: bool,
    pub focused: bool,
    pub dragging: bool,
    pub drop_target: bool,
    pub placeholder: bool,
}

impl IconViewModel {
    #[must_use]
    pub fn from_item(
        item: &DesktopItem,
        bitmap: Option<IconBitmap>,
        selected: bool,
        hovered: bool,
        focused: bool,
    ) -> Self {
        let label = item.effective_display_name();
        let label_lines = truncated_label_lines(&label);
        Self {
            item_id: item.id.clone(),
            label,
            tooltip: item.display_name.trim().to_owned(),
            label_lines,
            item_type: item.item_type,
            capabilities: item.capabilities.clone(),
            icon_key: item.icon_key.clone(),
            bitmap,
            selected,
            hovered,
            focused,
            dragging: false,
            drop_target: false,
            placeholder: false,
        }
    }

    #[must_use]
    pub fn without_bitmap(&self) -> Self {
        let mut cloned = self.clone();
        cloned.bitmap = None;
        cloned.placeholder = true;
        cloned
    }

    #[must_use]
    pub fn can_rename(&self) -> bool {
        self.capabilities.can_rename
    }

    #[must_use]
    pub fn can_delete(&self) -> bool {
        self.capabilities.can_delete
    }

    #[must_use]
    pub fn can_drag_out(&self) -> bool {
        self.capabilities.can_drag_out
    }
}

/// Split a display label into at most two short lines, ending with an ellipsis
/// when the full label cannot fit.
#[must_use]
pub fn truncated_label_lines(label: &str) -> [String; 2] {
    let trimmed = label.trim();
    if trimmed.is_empty() {
        return [
            icon_nest_domain::UNNAMED_ITEM_LABEL.to_owned(),
            String::new(),
        ];
    }
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() <= MAX_LABEL_CHARS_PER_LINE {
        return [chars.into_iter().collect(), String::new()];
    }
    let max_total = MAX_LABEL_CHARS_PER_LINE * 2;
    if chars.len() <= max_total {
        let first: String = chars[..MAX_LABEL_CHARS_PER_LINE].iter().collect();
        let second: String = chars[MAX_LABEL_CHARS_PER_LINE..].iter().collect();
        return [first, second];
    }
    let first: String = chars[..MAX_LABEL_CHARS_PER_LINE].iter().collect();
    let mut second: String = chars[MAX_LABEL_CHARS_PER_LINE..max_total - 1]
        .iter()
        .collect();
    second.push('…');
    [first, second]
}
