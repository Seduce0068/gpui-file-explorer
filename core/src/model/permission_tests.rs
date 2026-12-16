// SPDX-License-Identifier: AGPL-3.0-or-later
//! Unit tests (`permission_tests`) for `crate::model`.

use super::permissions_string;

#[test]
fn renders_common_modes() {
    assert_eq!(permissions_string(0o755), "rwxr-xr-x");
    assert_eq!(permissions_string(0o644), "rw-r--r--");
    assert_eq!(permissions_string(0o600), "rw-------");
    assert_eq!(permissions_string(0o000), "---------");
    assert_eq!(permissions_string(0o777), "rwxrwxrwx");
}
