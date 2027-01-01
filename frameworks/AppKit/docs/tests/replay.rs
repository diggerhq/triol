use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    rc::Rc,
};
use u08::*;

#[derive(Default)]
struct World {
    replies: VecDeque<(Panel, Option<Selection<String>>)>,
    files: HashMap<String, Vec<u8>>,
    alerts: Vec<NSAlert>,
    revoked: bool,
    reads: usize,
    writes: usize,
}
type State = Rc<RefCell<World>>;
struct App {
    sandbox: bool,
    state: State,
}
impl App {
    fn authorize(&self, file: &Selection<String>) -> Result<(), Error> {
        if self.sandbox && (self.state.borrow().revoked || file.grant.as_ref() != Some(&file.path))
        {
            return Err(Error::Denied);
        }
        Ok(())
    }
}
impl Host for App {
    type Grant = String;
    fn sandboxed(&self) -> bool {
        self.sandbox
    }
    fn panel(&mut self, kind: Panel) -> Result<Option<Selection<String>>, Error> {
        let (expected, reply) = self
            .state
            .borrow_mut()
            .replies
            .pop_front()
            .expect("unexpected panel");
        assert_eq!(kind, expected);
        Ok(reply)
    }
    fn read(&mut self, file: &Selection<String>, limit: usize) -> Result<Vec<u8>, Error> {
        self.state.borrow_mut().reads += 1;
        self.authorize(file)?;
        let state = self.state.borrow();
        let data = state.files.get(&file.path).ok_or(Error::Missing)?;
        if data.len() > limit {
            return Err(Error::Limit);
        }
        Ok(data.clone())
    }
    fn replace(&mut self, file: &Selection<String>, bytes: &[u8]) -> Result<(), Error> {
        self.state.borrow_mut().writes += 1;
        self.authorize(file)?;
        if file.path == "/locked" {
            return Err(Error::ReadOnly);
        }
        self.state
            .borrow_mut()
            .files
            .insert(file.path.clone(), bytes.into());
        Ok(())
    }
    fn present(&mut self, alert: NSAlert) {
        self.state.borrow_mut().alerts.push(alert)
    }
    fn unsupported(&mut self, what: &'static str) -> ! {
        panic!("T0 UNSUPPORTED 1 {what}")
    }
}
fn setup(sandbox: bool) -> (NSDocumentController<App>, State) {
    let state = State::default();
    for path in ["/note", "/locked"] {
        state
            .borrow_mut()
            .files
            .insert(path.into(), b"old".to_vec());
    }
    (
        NSDocumentController::new(App {
            sandbox,
            state: state.clone(),
        }),
        state,
    )
}
fn enqueue(state: &State, kind: Panel, path: &str, grant: Option<&str>) {
    let selection = (path != "cancel").then(|| Selection {
        path: path.into(),
        grant: grant.map(String::from),
    });
    state.borrow_mut().replies.push_back((kind, selection));
}
#[test]
fn replay_panels() {
    for sandbox in [false, true] {
        let (mut c, s) = setup(sandbox);
        let mut lines = include_str!("panels.txt").lines();
        assert_eq!(lines.next(), Some("v=0"));
        for line in lines {
            let (kind, path) = line.split_once(' ').unwrap();
            let kind = match kind {
                "open" => Panel::Open,
                "save" => Panel::Save,
                _ => panic!(),
            };
            enqueue(&s, kind, path, sandbox.then_some(path));
        }
        let id = c.open().unwrap().unwrap();
        assert_eq!(c.document(id).unwrap().bytes(), b"old");
        c.edit(id, vec![0, 255]).unwrap();
        assert_eq!(c.save_as(id), Ok(SaveResult::Saved));
        assert_eq!(s.borrow().files["/copy"], [0, 255]);
        assert_eq!(s.borrow().files["/note"], b"old");
        assert!(!c.document(id).unwrap().dirty());
        c.edit(id, b"new".to_vec()).unwrap();
        assert_eq!(c.save_as(id), Err(Error::ReadOnly));
        assert_eq!(
            s.borrow().alerts,
            [NSAlert {
                operation: Panel::Save,
                target: Some("/locked".into()),
                cause: Error::ReadOnly
            }]
        );
        assert!(s.borrow().alerts[0].message().contains("read-only"));
        assert_eq!(c.save_as(id), Ok(SaveResult::Cancelled));
        assert_eq!(s.borrow().writes, 2);
        assert_eq!(s.borrow().alerts.len(), 1);
        assert_eq!(s.borrow().files["/locked"], b"old");
        assert_eq!(c.document(id).unwrap().path(), Some("/copy"));
        assert!(c.document(id).unwrap().dirty());
        assert_eq!(c.recent(), ["/copy", "/note"]);
        assert_eq!(c.autosave(id), Ok(SaveResult::Saved));
        assert_eq!(s.borrow().files["/copy"], b"new");
        assert_eq!(c.autosave(id), Ok(SaveResult::Unchanged));
        assert_eq!(s.borrow().writes, 3);
        assert!(s.borrow().replies.is_empty());
    }
}
#[test]
fn grants_checked_before_io_and_on_reuse() {
    let (mut c, s) = setup(true);
    enqueue(&s, Panel::Open, "/note", None);
    assert_eq!(c.open(), Err(Error::Denied));
    assert_eq!(s.borrow().reads, 0);
    enqueue(&s, Panel::Open, "/note", Some("/other"));
    assert_eq!(c.open(), Err(Error::Denied));
    assert!(c.recent().is_empty());
    enqueue(&s, Panel::Open, "/note", Some("/note"));
    let id = c.open().unwrap().unwrap();
    c.edit(id, vec![1]).unwrap();
    enqueue(&s, Panel::Save, "/new", None);
    assert_eq!(c.save_as(id), Err(Error::Denied));
    assert_eq!(s.borrow().writes, 0);
    s.borrow_mut().revoked = true;
    assert_eq!(c.autosave(id), Err(Error::Denied));
    assert_eq!(s.borrow().files["/note"], b"old");
    assert!(c.document(id).unwrap().dirty());
}
#[test]
fn duplicate_and_conflicting_targets() {
    let (mut c, s) = setup(false);
    enqueue(&s, Panel::Open, "/note", None);
    let id = c.open().unwrap().unwrap();
    c.edit(id, vec![1]).unwrap();
    enqueue(&s, Panel::Open, "/note", None);
    assert_eq!(c.open(), Ok(Some(id)));
    assert_eq!(c.document(id).unwrap().bytes(), [1]);
    assert_eq!(s.borrow().reads, 1);
    let other = c.untitled().unwrap();
    c.edit(other, vec![2]).unwrap();
    assert_eq!(c.autosave(other), Ok(SaveResult::NeedsTarget));
    enqueue(&s, Panel::Save, "/note", None);
    assert_eq!(c.save(other), Err(Error::InUse));
    assert_eq!(s.borrow().writes, 0);
    assert_eq!(c.close(other, false), Err(Error::InUse));
    c.close(other, true).unwrap();
    assert_eq!(c.save(other), Err(Error::Missing));
    assert_eq!(c.save(id), Ok(SaveResult::Saved));
    assert_eq!(c.recent(), ["/note"]);
}
#[test]
fn failed_open_and_cancel() {
    let (mut c, s) = setup(false);
    enqueue(&s, Panel::Open, "cancel", None);
    assert_eq!(c.open(), Ok(None));
    assert!(s.borrow().alerts.is_empty());
    for path in ["relative", "/../file", "/a//b", "/x\0"] {
        enqueue(&s, Panel::Open, path, None);
        assert_eq!(c.open(), Err(Error::Denied));
    }
    assert_eq!(s.borrow().reads, 0);
    enqueue(&s, Panel::Open, "/missing", None);
    assert_eq!(c.open(), Err(Error::Missing));
    assert!(c.recent().is_empty());
}
#[test]
fn bounded_recents() {
    let (mut c, s) = setup(false);
    for i in 0..=MAX_RECENT {
        let id = c.untitled().unwrap();
        enqueue(&s, Panel::Save, &format!("/{i}"), None);
        assert_eq!(c.save(id), Ok(SaveResult::Saved));
        c.close(id, false).unwrap();
    }
    assert_eq!(c.recent().len(), MAX_RECENT);
    assert_eq!(c.recent().last().unwrap(), "/1");
}
#[test]
#[should_panic(expected = "T0 UNSUPPORTED 1 appkit_document")]
fn unsupported_stops() {
    setup(false).0.unsupported_selector()
}
