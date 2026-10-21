// A motion_list.bin from motion_lib's own serde form, as JSON (tools/george/mlyaml.py writes it
// from a motion_list.yml).
//
//   mlfromjson <in.json> <out.bin>
//
// The bin is written by motion_lib, the one writer this directory trusts, and read back before
// this exits: the list it reads must equal the one it was given, or nothing is left behind.
use motion_lib::mlist::MList;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: mlfromjson <in.json> <out.bin>");
        std::process::exit(2);
    }
    let text = std::fs::read_to_string(&args[1]).expect("read the json");
    let list: MList = match serde_json::from_str(&text) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("  REFUSING: {} is not a motion list: {e}", args[1]);
            std::process::exit(1);
        }
    };
    motion_lib::save(&args[2], &list).expect("write the motion list");
    let back = motion_lib::open(&args[2]).expect("read the motion list back");
    let same = back.motion_path == list.motion_path
        && back.list.len() == list.list.len()
        && back.list.iter().zip(list.list.iter()).all(|(a, b)| a == b);
    if !same {
        let _ = std::fs::remove_file(&args[2]);
        eprintln!("  REFUSING: {} did not read back as the list written; removed", args[2]);
        std::process::exit(1);
    }
    println!("  {}: {} motion(s), read back identical", args[2], list.list.len());
}
