// A motion_list.bin as motion_lib's own serde form, as JSON -- the inverse of mlfromjson.
//
//   mltojson <in.bin> <out.json>
//
// mod-builder/app edits a host's motion list in this form (the donors' flags and timing per ported
// motion, new entries for motions the host lacks) and writes it back with mlfromjson, so both
// directions go through motion_lib and nothing else parses the binary.
fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: mltojson <in.bin> <out.json>");
        std::process::exit(2);
    }
    let list = match motion_lib::open(&args[1]) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("  REFUSING: {} is not a motion list: {e:?}", args[1]);
            std::process::exit(1);
        }
    };
    let text = serde_json::to_string(&list).expect("serialise the motion list");
    std::fs::write(&args[2], text).expect("write the json");
    println!("  {}: {} motion(s)", args[2], list.list.len());
}
