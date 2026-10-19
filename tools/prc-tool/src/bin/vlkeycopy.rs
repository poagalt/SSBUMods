// Copies named KEYS of one param object from a donor fighter's vl.prc into the host's object of the
// same name, leaving everything else in the host exactly as it was.
//
// vlmerge copies or replaces a whole object. That is wrong when the host's object is its own and is
// only MISSING a few of the donor's keys: replacing Pikachu's `param_special_s` with Incineroar's
// crashed fighter load once (gen-vlprc.sh's header), and nothing of Skull Bash's needs to move to
// add seven critical-hit keys beside it.
//
// A list object (param_special_* is list[4], [0] the real struct) gets the keys in every entry,
// each from the donor's entry at the same index, so the entries keep one shape. A key the host
// already has is left alone and reported.
//
// usage: vlkeycopy <host vl.prc> <donor vl.prc> <object name> <out vl.prc> <key>...
use prc::hash40::{hash40, Hash40};
use prc::{ParamKind, ParamStruct};

fn copy_keys(host: &mut ParamStruct, donor: &ParamStruct, keys: &[(String, Hash40)], at: &str) -> usize {
    let mut added = 0;
    for (name, k) in keys {
        if host.0.iter().any(|(h, _)| h == k) {
            println!("  {at}: host already has {name}, left alone");
            continue;
        }
        let Some((_, v)) = donor.0.iter().find(|(h, _)| h == k) else {
            eprintln!("  {at}: donor has no {name}");
            std::process::exit(1);
        };
        host.0.push((*k, v.clone()));
        added += 1;
    }
    added
}

fn main() {
    let mut a = std::env::args().skip(1);
    let host_p = a.next().expect("host vl.prc");
    let donor_p = a.next().expect("donor vl.prc");
    let name = a.next().expect("object name, e.g. param_special_s");
    let out_p = a.next().expect("output path");
    let keys: Vec<(String, Hash40)> = a.map(|k| { let h = hash40(&k); (k, h) }).collect();
    assert!(!keys.is_empty(), "name at least one key");

    let mut host: ParamStruct = prc::open(&host_p).expect("parse host");
    let donor: ParamStruct = prc::open(&donor_p).expect("parse donor");
    let obj = hash40(&name);
    let Some((_, dv)) = donor.0.iter().find(|(h, _)| *h == obj) else {
        eprintln!("donor has no {name}");
        std::process::exit(1);
    };
    let Some(hi) = host.0.iter().position(|(h, _)| *h == obj) else {
        eprintln!("host has no {name}; vlkeycopy only adds keys to an object the host already has");
        std::process::exit(1);
    };
    let added = match (&mut host.0[hi].1, dv) {
        (ParamKind::Struct(hs), ParamKind::Struct(ds)) => copy_keys(hs, ds, &keys, &name),
        (ParamKind::List(hl), ParamKind::List(dl)) => {
            let mut n = 0;
            for (i, he) in hl.0.iter_mut().enumerate() {
                let de = dl.0.get(i).or_else(|| dl.0.first()).expect("donor list is empty");
                match (he, de) {
                    (ParamKind::Struct(hs), ParamKind::Struct(ds)) => {
                        n += copy_keys(hs, ds, &keys, &format!("{name}[{i}]"));
                    }
                    _ => {
                        eprintln!("{name}[{i}] is not a struct on both sides");
                        std::process::exit(1);
                    }
                }
            }
            n
        }
        _ => {
            eprintln!("{name} is not the same kind (struct/list) in host and donor");
            std::process::exit(1);
        }
    };
    println!("{name}: added {added} key value(s) from the donor");
    prc::save(&out_p, &host).expect("save");
    println!("wrote {out_p}");
}
