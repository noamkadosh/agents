/// PATH with the fake planner ahead of any installed one.
pub fn path_with_fake_planner() -> std::ffi::OsString {
    let fake = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/common/bin");
    let host = std::env::var_os("PATH").unwrap_or_default();
    std::env::join_paths(std::iter::once(fake).chain(std::env::split_paths(&host))).unwrap()
}
