//! Top-of-desktop placement in monitor-local logical pixels.
use icon_nest_domain::LogicalRect;

const MARGIN: f32 = 8.0;
const HEIGHT: f32 = 34.0;
const EXPANDED: f32 = 224.0;
const COMPACT: f32 = 128.0;

/// Reserve the expanded footprint even while compact, so hovering never moves
/// the center or covers an adjacent icon. Prefer the left gap on exact ties.
#[must_use]
pub fn island_rect(
    area: LogicalRect,
    obstacles: impl IntoIterator<Item = LogicalRect>,
    expanded: bool,
) -> Option<LogicalRect> {
    if area.width < EXPANDED + 2.0 * MARGIN || area.height < HEIGHT + 2.0 * MARGIN {
        return None;
    }
    let band = LogicalRect::new(area.x, area.y, area.width, HEIGHT + 2.0 * MARGIN);
    let mut blocks: Vec<_> = obstacles
        .into_iter()
        .filter(|r| r.intersects(band))
        .collect();
    blocks.sort_by(|a, b| a.x.total_cmp(&b.x));

    let ideal = area.x + (area.width - EXPANDED) / 2.0;
    let mut best: Option<f32> = None;
    let mut start = area.x + MARGIN;
    // The right boundary closes the final gap.
    blocks.push(LogicalRect::new(area.right(), area.y, 0.0, 0.0));
    for block in blocks {
        let end = block.x - MARGIN - EXPANDED;
        if start <= end {
            let x = ideal.clamp(start, end);
            if best.is_none_or(|old| (x - ideal).abs() < (old - ideal).abs()) {
                best = Some(x);
            }
        }
        start = start.max(block.right() + MARGIN);
    }
    let width = if expanded { EXPANDED } else { COMPACT };
    Some(LogicalRect::new(
        best? + (EXPANDED - width) / 2.0,
        area.y + MARGIN,
        width,
        HEIGHT,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::island_label;

    #[test]
    fn centers_in_logical_space_and_expands_in_place() {
        for scale in [1.0, 1.5, 2.0] {
            let area = LogicalRect::from_size(1920.0 / scale, 1040.0 / scale);
            for expanded in [false, true] {
                let rect = island_rect(area, [], expanded).unwrap();
                assert_eq!(rect.x + rect.width / 2.0, area.width / 2.0);
                assert_eq!(rect.y, 8.0);
            }
        }
    }

    #[test]
    fn nearest_gap_avoids_overlapping_obstacles_and_ignores_lower_rows() {
        let area = LogicalRect::from_size(1000.0, 800.0);
        let obstacles = [
            LogicalRect::new(450.0, 0.0, 200.0, 200.0),
            LogicalRect::new(420.0, 25.0, 88.0, 96.0),
            LogicalRect::new(0.0, 100.0, 1000.0, 100.0),
        ];
        let rect = island_rect(area, obstacles, true).unwrap();
        assert_eq!(rect.right(), 412.0);
        assert!(obstacles.iter().all(|r| !rect.intersects(*r)));
    }

    #[test]
    fn crowded_and_small_desktops_have_no_hitbox() {
        let area = LogicalRect::from_size(900.0, 400.0);
        assert_eq!(island_rect(area, [area], false), None);
        assert_eq!(
            island_rect(LogicalRect::from_size(239.0, 100.0), [], false),
            None
        );
        assert_eq!(
            island_rect(LogicalRect::from_size(900.0, 49.0), [], true),
            None
        );
    }

    #[test]
    fn hidden_always_explains_recovery() {
        assert_eq!(island_label(0, false, false), "桌面  0 项");
        assert!(island_label(12, false, true).contains("点击隐藏"));
        assert_eq!(island_label(12, true, false), island_label(12, true, true));
        assert!(island_label(12, true, false).contains("点击恢复"));
    }
}
