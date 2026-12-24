//! Settings in a temporary directory, for apps' tests. Needs the `testing` feature.

use std::path::{Path, PathBuf};

use crate::host::{Home, Roots};
use crate::{Namespace, Schema};

/// Every layer under `dir`: `schemas`, `vendor`, `admin`, `user`, `run` and `manifests`.
pub fn roots(dir: &Path) -> Roots {
    Roots::under(dir)
}

/// The user file of `T` under [`roots`]`(dir)`, where writes land.
///
/// # Panics
///
/// If `T`'s schema doesn't parse, which a generated client's always does.
pub fn user_file<T: Namespace>(dir: &Path) -> PathBuf {
    let schema = Schema::parse(T::SCHEMA).expect("a client's schema parses");
    Home::of(&roots(dir).user_dir.expect("set"), &schema).main_file()
}
