//! Recompile l'application quand une migration est ajoutée ou retirée.

fn main() {
    println!("cargo::rerun-if-changed=database/migrations");
}
