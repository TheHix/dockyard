use dockyard_core::{Name, Problem};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Pane {
    Local,
    Remote,
}

#[derive(Clone)]
pub enum Move {
    Enter(Name),
    Queue(Vec<Name>),
    Ancestor(usize),
    Back,
    Forward,
}

#[derive(Clone, Default)]
pub struct Location {
    path: Vec<Name>,
    back: Vec<Vec<Name>>,
    forward: Vec<Vec<Name>>,
}
impl Location {
    pub fn path(&self) -> &[Name] {
        &self.path
    }
    pub fn can_back(&self) -> bool {
        !self.back.is_empty()
    }
    pub fn can_forward(&self) -> bool {
        !self.forward.is_empty()
    }
    pub(crate) fn apply(&mut self, step: Move) -> Result<(), Problem> {
        let target = match step {
            Move::Back => {
                let prev = self.back.pop().ok_or(Problem::Name)?;
                self.forward.push(std::mem::replace(&mut self.path, prev));
                return Ok(());
            }
            Move::Forward => self.forward.pop().ok_or(Problem::Name)?,
            Move::Queue(names) => {
                self.forward.clear();
                names
            }
            Move::Enter(name) => {
                self.forward.clear();
                let mut next = self.path.clone();
                next.push(name);
                next
            }
            Move::Ancestor(n) => {
                if n >= self.path.len() {
                    return Err(Problem::Name);
                }
                self.forward.clear();
                self.path[..n].to_vec()
            }
        };
        if self.back.len() >= 64 {
            self.back.remove(0);
        }
        self.back.push(std::mem::replace(&mut self.path, target));
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn branching_discards_forward_history_and_stops_at_root() {
        let mut path = Location::default();
        for name in ["photos", "2026"] {
            path.apply(Move::Enter(Name::parse(name).unwrap())).unwrap();
        }

        path.apply(Move::Ancestor(0)).unwrap();
        assert!(path.apply(Move::Ancestor(0)).is_err());
        path.apply(Move::Back).unwrap();
        assert_eq!(path.path().len(), 2);
        path.apply(Move::Ancestor(1)).unwrap();

        assert!(!path.can_forward());
        assert_eq!(path.path()[0].as_str(), "photos");
    }
}
