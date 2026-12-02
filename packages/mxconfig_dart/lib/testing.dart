/// Test support: settings over a directory of the test's own.
///
/// Opening this way skips the system's layers and the daemon, so apps never import it.
library;

export 'src/settings.dart' show openIn, useUserDir;
