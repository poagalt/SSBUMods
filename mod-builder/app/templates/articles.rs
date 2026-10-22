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
    /// Its donor's entry in donor_params::DONORS, when its spawn code reads the donor's params.
    pub donor_params: Option<usize>,
}

include!("articles_table.rs");

#[path = "articles_hooks.rs"]
mod hooks;

pub fn install() {
    for c in CLONES.iter() {
        // `clone_one` (articles_table.rs) is the call for the smashline crate this plugin is built
        // against: its shape changed in HDR-Development/smashline#87 (generate.smashline_api).
        let i = clone_one(c);
        c.index.store(i, Ordering::Release);
        donor_params::note(format!("clone {} ({}'s weapon {:#x}): index {}, article id {}", c.name, c.donor, c.weapon, i,
                                   if i < 0 { "none".to_string() } else { format!("{:#x}", HOST_ARTICLES + i) }));
    }
    donor_params::install();
    hooks::install();
}

/// THE PORTED SCRIPTS NAME A CLONE BY A VIRTUAL ID, one no fighter has an article at, and the hooks
/// in articles_hooks.rs (every ArticleModule call they make) turn it into the real one. A real id
/// is only known once smashline has cloned, and is none at all when the clone failed or its donor's
/// param object cannot be made -- and no number stands for "none": the engine checks an article id
/// with a SIGNED compare against its count (main 0x3d40c0) and then indexes its descriptor table,
/// so -1 would be read out of bounds, not refused.
pub const VIRTUAL: i32 = 0x7000;

pub fn id(n: usize) -> i32 {
    VIRTUAL + n as i32
}

/// Clone `n`'s real article id, or None when it did not clone or its donor's param object cannot be
/// made yet (donor_params.rs).
pub unsafe fn real(n: usize) -> Option<i32> {
    let i = CLONES[n].index.load(Ordering::Acquire);
    if i < 0 {
        return None;
    }
    if let Some(d) = CLONES[n].donor_params {
        if !donor_params::ready(d) {
            return None;
        }
    }
    Some(HOST_ARTICLES + i)
}

/// For the hooks: None for an id that is not a clone's virtual one (the call passes through),
/// Some(the real id) for one that is, Some(None) when that clone has no real id (the call does nothing).
pub unsafe fn route(_boma: *mut smash::app::BattleObjectModuleAccessor, id: i32) -> Option<Option<i32>> {
    if id < VIRTUAL || id >= VIRTUAL + CLONES.len() as i32 {
        return None;
    }
    let r = real((id - VIRTUAL) as usize);
    if r.is_none() && PROBES < 8 {
        PROBES += 1;
        donor_params::note(format!("route: clone {} has no real id (index {}): the call does nothing",
                                   id - VIRTUAL, CLONES[(id - VIRTUAL) as usize].index.load(Ordering::Acquire)));
    }
    Some(r)
}

static mut PROBES: u32 = 0;

/// THE PROBE, from the generated generate hooks (articles_hooks.rs): what a clone's generate became
/// and what the engine answered (an object id; BATTLE_OBJECT_ID_INVALID, 0x50000000, is none).
pub unsafe fn spawned(what: &str, boma: *mut smash::app::BattleObjectModuleAccessor, virtual_id: i32, real: i32, object: u64) {
    if PROBES < 8 {
        PROBES += 1;
        donor_params::note(format!("{}({:#x} -> article {:#x}) = object {:#x}; {}; {}", what, virtual_id, real, object,
                                   exists(boma, real), aftermath(real)));
    }
}

/// THE SECOND PROBE (2026-10-22): the donor's generate callback (Mii Gunner's bullet, main 0xd75440)
/// creates the weapon itself and returns 0 even on its own fighter, so the engine's answer says
/// nothing. What does: whether the article exists afterwards, and whether the donor's module -- the
/// clone's own code, its statuses and scripts -- is loaded (a symbol only lua2cpp_<donor>.nro defines;
/// main only imports it).
unsafe fn aftermath(real: i32) -> String {
    let n = CLONES.iter().position(|c| HOST_ARTICLES + c.index.load(Ordering::Acquire) == real);
    let donor = n.map(|n| CLONES[n].donor).unwrap_or("?");
    let sym = format!("_ZN7lua2cpp{}create_agent_fighter_status_script_{}EN3phx6Hash40EPN3app12BattleObjectEPNS2_26BattleObjectModuleAccessorEP9lua_State\0",
                      "create_agent_fighter_status_script_".len() + donor.len(), donor);
    let mut out: usize = 0;
    let loaded = skyline::nn::ro::LookupSymbol(&mut out as *mut usize, sym.as_ptr()) == 0 && out != 0;
    format!("lua2cpp_{} loaded: {} ({:#x})", donor, loaded, out)
}

/// The article's existence after a generate, read on the same call (the hook's caller is the owner).
pub unsafe fn exists(boma: *mut smash::app::BattleObjectModuleAccessor, real: i32) -> String {
    use smash::app::lua_bind::ArticleModule;
    format!("exists {}, active {}", ArticleModule::is_exist(boma, real), ArticleModule::get_active_num(boma, real))
}
