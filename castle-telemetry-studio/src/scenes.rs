use crate::session::Tick;

#[derive(Debug, PartialEq)]
pub struct SceneSpan {
    /// Cursor positions in the selected context, end exclusive.
    pub start: usize,
    pub end: usize,
    pub name: String,
    pub scene_id: u64,
}

pub fn spans(ticks: &[Tick], indices: &[usize]) -> Vec<SceneSpan> {
    let mut out: Vec<SceneSpan> = Vec::new();
    for (cursor, &index) in indices.iter().enumerate() {
        let t = &ticks[index];
        if let Some(last) = out.last_mut()
            && last.name == t.scene()
            && last.scene_id == t.scene_id()
        {
            last.end = cursor + 1;
        } else {
            out.push(SceneSpan {
                start: cursor,
                end: cursor + 1,
                name: t.scene().into(),
                scene_id: t.scene_id(),
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn visits_and_unknown_intervals_are_not_merged() {
        let ticks: Vec<_> = [
            ("map", 1),
            ("map", 1),
            ("level21", 2),
            ("map", 3),
            ("", 0),
            ("map", 4),
        ]
        .into_iter()
        .map(|(name, id)| Tick {
            snapshot: Some(
                crate::session::Snapshot {
                    scene: name.into(),
                    scene_id: id,
                    flags: 0,
                    insane_mode: None,
                }
                .into(),
            ),
            ..Default::default()
        })
        .collect();
        let s = spans(&ticks, &[0, 1, 2, 3, 4, 5]);
        assert_eq!(
            s.iter().map(|s| (s.start, s.end)).collect::<Vec<_>>(),
            vec![(0, 2), (2, 3), (3, 4), (4, 5), (5, 6)]
        );
        assert_eq!(spans(&ticks, &[]), vec![]);
    }
}
