//! ARTICLES CLONED FROM THEIR DONORS (mod-builder's "clone articles" option).
//!
//! A ported move that spawns an object -- Mii Gunner's forward-air bullet -- spawns it through
//! `ArticleModule::generate_article(boma, FIGHTER_<DONOR>_GENERATE_ARTICLE_X)`, and that number is
//! the DONOR's: on the host it names one of the host's own articles (Mario's Cappy, article 5, is
//! Fox's Arwing shot). So the donor's weapon is cloned onto the host kind with smashline's
//! `clone_weapon`, keeping the donor's own code, and the ported scripts ask `id(n)` for its number.
//!
//! THE RULES, each paid for in Rat of Doom (pikachu-moveset/docs/the-article-path.md):
//! * cloned here, at plugin load, before any match: smashline builds the host's article table from
//!   its clone list when a fighter is set up;
//! * the id is the host's own article count plus the index `clone_weapon` returns -- never a
//!   constant, because every plugin that clones onto the same host kind adds to the same list;
//! * only weapons whose native code never reads the donor's param entry unguarded (the
//!   `check-article-donor-params.sh` audit, run by the builder) are cloned, or whose only such
//!   reads are in their spawn callback: for those the character makes the donor's param object
//!   itself (donor_params.rs);
//! * the article's files ship as real copies in every one of the host's own costumes, because every
//!   fighter of the kind preloads every article it owns (the generator and gen-config do this).
use std::sync::atomic::{AtomicI32, Ordering};

#[path = "donor_params.rs"]
pub mod donor_params;

pub struct Clone {
    pub donor: &'static str,
    pub weapon: i32,
    pub name: &'static str,
    pub index: AtomicI32,
}

include!("articles_table.rs");

pub fn install() {
    for c in CLONES.iter() {
        let i = smashline::clone_weapon(c.donor, c.weapon, HOST, c.name, true);
        c.index.store(i, Ordering::Release);
    }
    donor_params::install();
}

/// The host-side article id of clone `n`, or -1 when it did not clone (which generates nothing).
pub fn id(n: usize) -> i32 {
    let i = CLONES[n].index.load(Ordering::Acquire);
    if i < 0 {
        -1
    } else {
        HOST_ARTICLES + i
    }
}
