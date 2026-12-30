//! Whose song comes next.

/// The order in which the coming songs go round among those who added them: everyone's own songs
/// stay in their order. `last` added the song that plays now, and so comes last. Gives the places
/// in `by`.
pub fn fair_order<T: PartialEq>(by: &[T], last: Option<&T>) -> Vec<usize> {
    let mut people: Vec<(&T, Vec<usize>)> = vec![];
    for (i, who) in by.iter().enumerate() {
        match people.iter_mut().find(|(p, _)| *p == who) {
            Some((_, songs)) => songs.push(i),
            None => people.push((who, vec![i])),
        }
    }
    if let Some(at) = people.iter().position(|(p, _)| Some(*p) == last) {
        let me = people.remove(at);
        people.push(me);
    }
    let rounds = people.iter().map(|(_, s)| s.len()).max().unwrap_or(0);
    (0..rounds)
        .flat_map(|r| people.iter().filter_map(move |(_, s)| s.get(r).copied()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn songs_go_round() {
        let by = ["a", "a", "a", "b", "c", "b"];
        assert_eq!(fair_order(&by, None), [0, 3, 4, 1, 5, 2]);
        assert_eq!(fair_order(&by, Some(&"a")), [3, 4, 0, 5, 1, 2]);
        assert_eq!(fair_order(&by, Some(&"z")), [0, 3, 4, 1, 5, 2]);
        assert!(fair_order::<&str>(&[], None).is_empty());
        // Once in order, it stays: nothing jumps about when it is asked for again.
        let done: Vec<_> = fair_order(&by, None).into_iter().map(|i| by[i]).collect();
        assert_eq!(fair_order(&done, None), [0, 1, 2, 3, 4, 5]);
    }
}
