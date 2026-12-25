//! Tests for the generated client, used as an app would.

use std::fs;

use mxconfig::host::Roots;
use mxconfig::{ErrorKind, Event, FromSettings, Outcome, Schema, Source, State, Value};
use mxconfig_example::DemoSettings;
use mxconfig_example::demo_settings::{Change, ColorsMode};
use tempfile::TempDir;

/// The v1 schema: has `colors.radius` but no `colors.mode`.
const V1: &str = r#"
namespace = "org.mechanix.demo"
version = 1

[groups.colors]
label = "Colors"

[keys.colors.radius]
type = "integer"
default = 8
label = "Corner radius"
description = "Corner radius in pixels."
"#;

/// A source whose only layer is the user directory `dir`, for tests.
fn in_dir(dir: &TempDir) -> Source {
    Source::with_roots(Roots {
        user_dir: Some(dir.path().into()),
        ..Roots::default()
    })
}

/// Open the demo namespace as an app does.
fn opened(dir: &TempDir) -> (Source, DemoSettings) {
    let source = in_dir(dir);
    let demo = request::<DemoSettings>(&source).unwrap();
    (source, demo)
}

/// Request client `T` from files, which answer at once.
fn request<T: FromSettings + mxconfig::Namespace>(source: &Source) -> Result<T, mxconfig::Error> {
    let ticket = source.request::<T>();
    let outcomes = source.outcomes();
    outcomes
        .iter()
        .find_map(|o| ticket.opened(o))
        .expect("answered at once")
}

/// An app handles its namespace's outcomes as typed events, with no tickets.
#[test]
fn an_app_handles_typed_events() {
    let dir = TempDir::new().unwrap();
    let source = in_dir(&dir);
    source.request::<DemoSettings>();

    let mut events = Vec::new();
    let mut demo = None;
    for outcome in source.outcomes() {
        match outcome.event::<DemoSettings>() {
            Some(Event::Opened(opened)) => {
                opened.colors().set_accent("#ff0000");
                opened.colors().set_scale(9.0);
                demo = Some(opened);
            }
            Some(event) => events.push(event),
            None => {}
        }
    }
    assert!(demo.is_some(), "files answer at once");
    for outcome in source.outcomes() {
        events.extend(outcome.event::<DemoSettings>());
    }
    // The accent landed. The scale was out of range, so it still holds its value.
    let changed = Change::ColorsAccent("#ff0000".into());
    let [Event::Changed(c), Event::WriteFailed { error, current }] = &*events else {
        panic!("{events:?}")
    };
    assert_eq!(*c, changed);
    assert_eq!(error.kind(), ErrorKind::Invalid, "{error}");
    assert_eq!(current, &[Change::ColorsScale(1.0)]);

    // Another namespace's outcomes are not this client's events.
    let other = Outcome::Detached {
        namespace: "org.mechanix.other".into(),
        cause: mxconfig::Detach::Moved,
    };
    assert!(other.event::<DemoSettings>().is_none());
}

#[test]
fn an_app_reads_its_defaults() {
    let dir = TempDir::new().unwrap();
    let (_source, demo) = opened(&dir);

    assert_eq!(demo.colors().accent(), "#7aa2f7");
    assert_eq!(demo.colors().corner_radius(), 8);
    assert_eq!(demo.colors().mode(), ColorsMode::Dark);
    assert_eq!(demo.colors().scale(), 1.0);
    assert!(!demo.verbose());
    assert_eq!(demo.nickname(), None, "a key with no default starts unset");
    assert_eq!(demo.zoom_steps(), [1.0, 1.25, 1.5]);
    assert_eq!(demo.settings().revision(), 0);
    assert_eq!(demo.settings().describe().keys().len(), 8);
}

#[test]
fn an_edit_writes_several_keys_as_one_batch() {
    let dir = TempDir::new().unwrap();
    let (source, demo) = opened(&dir);

    demo.set_nickname("aux");
    source.outcomes();
    demo.edit()
        .colors_accent("#ff0000")
        .colors_mode(ColorsMode::Light)
        .verbose(true)
        .clear_nickname()
        .write();
    let mut changes: Vec<Change> = source
        .outcomes()
        .iter()
        .filter_map(|o| match o.event::<DemoSettings>()? {
            Event::Changed(change) => Some(change),
            _ => None,
        })
        .collect();
    changes.sort_by_key(|c| format!("{c:?}"));
    assert_eq!(
        changes,
        vec![
            Change::ColorsAccent("#ff0000".into()),
            Change::ColorsMode(ColorsMode::Light),
            Change::Nickname(None),
            Change::Verbose(true),
        ]
    );
    assert_eq!(demo.settings().revision(), 2, "one write after the first");

    demo.edit().write();
    assert!(source.outcomes().is_empty(), "an empty edit writes nothing");
}

#[test]
fn an_app_writes_and_observes_change() {
    let dir = TempDir::new().unwrap();
    let (source, demo) = opened(&dir);

    // The change arrives as a typed `Changed`.
    demo.colors().set_accent("#ff0000");
    let typed: Vec<Change> = source
        .outcomes()
        .iter()
        .filter_map(|o| match o.event::<DemoSettings>()? {
            Event::Changed(change) => Some(change),
            _ => None,
        })
        .collect();
    assert_eq!(typed, vec![Change::ColorsAccent("#ff0000".into())]);
    assert_eq!(demo.colors().accent(), "#ff0000");
    assert_eq!(demo.settings().revision(), 1);

    demo.colors().set_mode(ColorsMode::Light);
    assert_eq!(demo.colors().mode(), ColorsMode::Light);
    assert_eq!(ColorsMode::Light.as_str(), "light");
    assert_eq!(ColorsMode::parse("dark"), Some(ColorsMode::Dark));
    assert_eq!(ColorsMode::parse("sepia"), None);

    demo.set_nickname("aux");
    assert_eq!(demo.nickname(), Some("aux".to_string()));
    demo.clear_nickname();
    assert_eq!(demo.nickname(), None);

    demo.colors().set_scale(9.0);
    assert_eq!(demo.colors().scale(), 1.0, "out of range");
    demo.set_verbose(true);
    assert!(demo.verbose());

    // Datetimes are read and written as datetimes.
    let when: mxconfig::Datetime = "1979-05-27T07:32:00Z".parse().unwrap();
    demo.set_last_seen(when);
    assert_eq!(demo.last_seen(), Some(when));

    // The typed client and the generic handle agree.
    assert_eq!(
        demo.settings().get("colors.accent"),
        Some(mxconfig::Value::String("#ff0000".into()))
    );
}

#[test]
fn an_old_settings_file_migrates_on_open() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("org.mechanix.demo").join("config.toml");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "[colors]\nradius = 12\n").unwrap();
    fs::write(path.with_file_name("config.toml.state"), "version = 1\n").unwrap();

    // Opening the v1 file migrates it to the schema's version.
    let (_source, demo) = opened(&dir);
    assert_eq!(demo.settings().describe().version(), 2);
    assert_eq!(
        demo.colors().corner_radius(),
        12,
        "the renamed key kept its value"
    );
    assert_eq!(
        demo.colors().mode(),
        ColorsMode::Dark,
        "the added key took the default"
    );

    demo.colors().set_mode(ColorsMode::Light);
    // A v2 handle holds the file, so v1 opens only once it is gone.
    let refused = in_dir(&dir).open_schema(Schema::parse(V1).unwrap());
    assert_eq!(refused.unwrap_err().kind(), ErrorKind::VersionConflict);
    drop(demo);

    // A downgrade undoes the rename. The newer key stays in the file, unknown to v1.
    let v1 = in_dir(&dir)
        .open_schema(Schema::parse(V1).unwrap())
        .unwrap();
    assert_eq!(v1.describe().version(), 1);
    assert_eq!(v1.get("colors.radius"), Some(Value::Integer(12)));
    assert_eq!(v1.get("colors.mode"), None, "unknown to v1");
    drop(v1);

    // Upgrading again finds the user's value where it was.
    let (_source, demo) = opened(&dir);
    assert_eq!(demo.colors().mode(), ColorsMode::Light);
}

/// A client of only the keys it reads.
mod trimmed {
    mxconfig::client!("schema/org.mechanix.demo.toml", keys = ["colors.accent"]);
}

/// A client named apart from its namespace.
mod named {
    mxconfig::client!(
        "schema/org.mechanix.demo.toml",
        name = "panel",
        keys = ["colors.accent"]
    );
}

#[test]
fn a_client_takes_the_name_it_is_given() {
    let dir = TempDir::new().unwrap();
    let panel: named::PanelSettings = request(&in_dir(&dir)).unwrap();
    assert_eq!(panel.colors().accent(), "#7aa2f7");
    let _: Option<named::panel_settings::Change> = None;
}

/// A client whose names hide standard ones.
mod clashing {
    // Hides `Some` and `None` with the `vec` enum's values.
    #[allow(unused_imports, reason = "it only needs to hide the prelude")]
    use self::settings_settings::Vec::*;

    mxconfig::client!("tests/schemas/org.mechanix.app.settings.toml");
}

#[test]
fn a_client_named_like_standard_types_works() {
    let dir = TempDir::new().unwrap();
    let settings: clashing::SettingsSettings = request(&in_dir(&dir)).unwrap();
    assert_eq!(settings.into_().string(), "text");
    assert!(settings.option().core());
    assert!(matches!(
        settings.vec(),
        clashing::settings_settings::Vec::None
    ));
    assert_eq!(settings.type_(), None);
    assert_eq!(settings.self_(), None);
    assert_eq!(settings.settings_(), None);
    assert_eq!(settings.try_into_(), None);
    assert_eq!(settings._1x(), None);
    assert_eq!(settings.settings().state(), State::Live);
}

/// An app's test keeps every layer in a temp dir, and finds the file a write lands in.
#[test]
fn the_testing_helpers_keep_settings_in_a_temp_dir() {
    let dir = TempDir::new().unwrap();
    let source = Source::with_roots(mxconfig::testing::roots(dir.path()));
    let demo: DemoSettings = request(&source).unwrap();
    demo.set_nickname("aux");
    source.outcomes();
    let file = mxconfig::testing::user_file::<DemoSettings>(dir.path());
    assert_eq!(file, dir.path().join("user/org.mechanix.demo/config.toml"));
    assert!(fs::read_to_string(file).unwrap().contains("aux"));
}

/// A client with typed arrays.
mod lists {
    mxconfig::client!("tests/schemas/org.mechanix.app.lists.toml");
}

#[test]
fn arrays_with_an_element_type_are_typed() {
    use lists::lists_settings::{Change, Modes};

    let dir = TempDir::new().unwrap();
    let source = in_dir(&dir);
    let lists: lists::ListsSettings = request(&source).unwrap();
    assert_eq!(lists.levels(), vec![0.0, 0.5, 1.0]);
    assert_eq!(lists.names(), None);
    assert_eq!(lists.counts(), Vec::<i64>::new());
    assert_eq!(lists.modes(), vec![Modes::Fast]);
    assert_eq!(lists.scale(), 2.0);

    lists
        .edit()
        .levels([0.2, 0.8])
        .names(["a", "b"])
        .modes([Modes::Slow, Modes::Fast])
        .write();
    let mut changes: Vec<Change> = source
        .outcomes()
        .iter()
        .filter_map(|o| match o.event::<lists::ListsSettings>()? {
            Event::Changed(change) => Some(change),
            _ => None,
        })
        .collect();
    changes.sort_by_key(|c| format!("{c:?}"));
    assert_eq!(
        changes,
        [
            Change::Levels(vec![0.2, 0.8]),
            Change::Modes(vec![Modes::Slow, Modes::Fast]),
            Change::Names(Some(vec!["a".into(), "b".into()])),
        ]
    );
    assert_eq!(lists.names(), Some(vec!["a".to_string(), "b".to_string()]));

    // A non-finite element is refused, and the key keeps its value.
    lists.set_levels([f64::NAN]);
    let events: Vec<_> = source
        .outcomes()
        .iter()
        .filter_map(Outcome::event::<lists::ListsSettings>)
        .collect();
    let [Event::WriteFailed { error, .. }] = &*events else {
        panic!("{events:?}")
    };
    assert_eq!(error.kind(), ErrorKind::Invalid, "{error}");
    assert_eq!(lists.levels(), vec![0.2, 0.8]);
}

#[test]
fn a_trimmed_client_carries_only_its_keys() {
    use mxconfig::Namespace;
    let carried = Schema::parse(trimmed::DemoSettings::SCHEMA).unwrap();
    let paths: Vec<&str> = carried.keys().iter().map(|k| k.path.as_str()).collect();
    assert_eq!(paths, ["colors.accent"]);

    let dir = TempDir::new().unwrap();
    let demo: trimmed::DemoSettings = request(&in_dir(&dir)).unwrap();
    assert_eq!(demo.colors().accent(), "#7aa2f7");
    drop(demo);

    // While an older build holds the file, it reads, since v2 renamed only `colors.radius`.
    let _older = in_dir(&dir)
        .open_schema(Schema::parse(V1).unwrap())
        .unwrap();
    let source = in_dir(&dir);
    let demo: trimmed::DemoSettings = request(&source).unwrap();
    assert_eq!(demo.settings().state(), State::ReadOnly { holder: 1 });
    assert_eq!(demo.colors().accent(), "#7aa2f7");
    demo.colors().set_accent("#ff0000");
    let events: Vec<_> = source
        .outcomes()
        .iter()
        .filter_map(Outcome::event::<trimmed::DemoSettings>)
        .collect();
    let [Event::WriteFailed { error, .. }] = &*events else {
        panic!("{events:?}")
    };
    assert_eq!(error.kind(), ErrorKind::VersionConflict, "{error}");
}
