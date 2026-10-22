// -Bsymbolic: this plugin's references to its own exported functions resolve to its own copies at
// link time. Without it, `install_hook!` takes each hook's address through the dynamic symbol table,
// and another plugin loaded first that exports the same name (every #[skyline::hook] is
// #[no_mangle]) has its function installed instead of ours. tools/check-plugin-binding.py checks
// the built plugin.
fn main() {
    println!("cargo:rustc-cdylib-link-arg=-Bsymbolic");
}
