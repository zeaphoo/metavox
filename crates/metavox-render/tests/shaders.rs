// Guards against runtime panics from invalid WGSL (like dynamic indexing of a
// const array): every shader in shaders/ must pass naga validation.
use std::path::Path;

#[test]
fn all_wgsl_shaders_validate() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("shaders");
    let mut validated = 0;
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|e| e.to_str()) != Some("wgsl") {
            continue;
        }
        let source = std::fs::read_to_string(&path).unwrap();
        let module = naga::front::wgsl::parse_str(&source)
            .unwrap_or_else(|e| panic!("{}: parse failed: {e}", path.display()));
        let mut validator = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        );
        validator
            .validate(&module)
            .unwrap_or_else(|e| panic!("{}: validation failed: {e}", path.display()));
        validated += 1;
    }
    assert!(validated >= 10, "only {validated} shaders found");
}
