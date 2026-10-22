# SSBU modding Discord research, second pass (2026-10-22)

Source: the "Smash Ultimate Modding Hub" server (447823426061860879), read-only. This pass read channel history in full where it mattered (#fighter-code-editsss 9/14 to 10/22, #tool-dev, #dev-discussion, #tool-updates, #effect-edits, #modding-discussion and #fighter-cpu-edits from summer 2026 on), the pins of #fighter-code-editsss, #effect-edits, #audio and #modsharing, the #faq forum, and targeted searches across the server. Where a Discord finding pointed at a GitHub page (smashline PR #87, ozone, nro-hook, SSBU-Dumped-Scripts), the page was read too; those items are marked "(GitHub)".

Confidence key, as in the 10-21 file: **E** = stated by an experienced, recognised modder or tool author (WuBoy, blujay, TNN, mRama, C#, GoldMario777, CorbataLM, Lily λ, PhazoGanon, Coolsonickirby, dbs, nozzly); **U** = a user report, not confirmed; **G** = a guess, an inference, or an unanswered question.

Nothing in the 10-21 file is repeated here unless this pass adds to it or contradicts it.

---

## 1. Smashline PR #87 ("Cloning experiments") and ozone

### What PR #87 is (GitHub, read 10-22)

- **Status:** open, 34 commits, still being pushed to (last commits 10-22: "more strict cloning rules", "fix getting original vtable"). Branch `cloning-experiments`. It is a **breaking** change: mods built against earlier smashline are not compatible with it.
- **It requires ozone** (the PR description links WuBoytH/ozone releases).
- **clone_weapon's call and return changed.** New form: `clone_weapon(fighter_name, new_article_name, base_weapon_kind, use_original_code)` returning a struct with `generate_id` and `weapon_id`. Cloned weapons now get **unique weapon IDs**, and the returned `generate_id` is the one to pass to ArticleModule. The `static mut ID = vanilla_count; ID += clone_weapon(...)` pattern from the 10-21 notes no longer applies after the merge.
- **A clone always copies an unmodified ArticleDescriptor**, so `update_weapon_count` or `replace_article_descriptor_func` on the base weapon does not touch the clone.
- **Weapons can now be cloned onto fighters that own character items** (Toon Link, Snake): the game keeps item articles at the end of the descriptor table, and the clone can now sit after them.
- **`update_weapon_count(fighter_kind, generate_article_id, count)`** and **`whitelist_kirby_copy_article(fighter_kind, generate_article_id)`** changed signature to remove weapon/item ambiguity. Kirby now reads the copied fighter's article data after modifications, so he can use cloned articles once whitelisted.
- **New APIs:** `enable_weapon_module` (most modules are off on weapons), `replace_weapon_vtable` / `get_original_weapon_vtable` (calling it with a clone's ID returns the base weapon's vtable), `replace_fighter_vtable` and `replace_fighter_vtable_costume` (per-costume vtable replacement), `replace_article_descriptor_func` (init and fini/shoot callbacks; WuBoy does not recommend using them).
- **Bugs it fixes:** a cloned article and its base article sharing file data when both load on the same costume slot; **a crash whenever anyone other than the owner spawns the clone, which is what broke Villager/Isabelle pocketing and Kirby**; "potentially" the infinite load with `use_original_code = true`; and a crash when `game_aircatch` is installed on `luigi_plunger` and Luigi lands during zair (WuBoy confirmed this last one as a known unwrap panic, #fighter-code-editsss 10/2026).
- **Known limitations:** cloning an article onto its own fighter under the same name (mario_fireball onto mario) makes the original use the clone's params; **two movesets cloning same-named articles onto one fighter conflict**, and the PR now makes smashline panic in that case.

### What Discord says about it

- **WuBoy announced the merge** "very soon, hopefully within a week" and asked moveset authors to switch their Cargo.toml to the `cloning-experiments` branch and read the PR description; plugins that touch nothing the PR changes need no change (#fighter-code-editsss, 10/16/2026). **E.** No one in the channel had reported results with the branch by 10-22. **G.**
- **Same-host article naming convention (before the PR):** two movesets on the same vanilla host that clone the same article conflict unless they use the same agent name; the recommended form is `[fighter]_[article]cloned`, applied everywhere the name appears (status/ACMD installs, the clone_weapon call, the article folder, config.json) (HotboxModule, #fighter-code-editsss 5/2026 and 7/2026). **U.** The PR's own naming limitation makes this matter more after the merge.
- **update_weapon_count did not work on clones** under the current release (Yolarr 10/2024; VernonViper, who got 10 instances from a cloned fireball plus capsule and could raise the cap only on a vanilla article, 10/2026; C# suspected another hard pool limit, 10/2026). **U/E.** The PR's new signature takes the clone's generate ID, which may fix this. **G.**
- **Status line order** for smashline 2 status installs is Pre, Init, Main, Exit, End, Exec, and an agent-reset callback installed on an Agent needs no fighter-kind check (WuBoy, #fighter-code-editsss 10/2026). **E.**

### Ozone

- **What it is:** WuBoytH/ozone, "a plugin loader for Super Smash Bros. Ultimate" meant as a drop-in Skyline replacement. All Skyline plugins are meant to work unchanged. It installs as `subsdk9` in the game's exefs (GitHub README). Releases: 1.0.0 (9/16/2026), 1.1.0 (9/28: inline hooks now preserve the comparison flags), 1.1.1 (9/30: logging and socket sizes), 1.1.2 (10/8). It writes its own crash report (`crash_report.txt`, headed "ozone: user exception"), naming the plugin and offset of the faulting address. (GitHub.)
- **TNN now tells crashing users to replace Skyline with Ozone**, calling it more stable and backward compatible, in #mod-help at least eight times between 9/23 and 10/15/2026. GoldMario777 described it as "to skyline what smashline 2 is to smashline 1" (#mod-help 10/16/2026). **E.** Users who switched still post crashes, now as ozone reports (Kizuna Aiz 10/2026, Hydro 10/2026). **U.**
- **How ozone loads plugins (GitHub source, `ozone/src/lib.rs`, `loader.rs`; G as to behaviour):**
  - It lists `skyline/plugins/` with `read_dir`, keeps only `.nro` files, and does **not sort** them, so the order is the SD card's directory order rather than guaranteed alphabetical.
  - It registers one NRR for all of them, **maps every plugin first with `BindFlag_Now`**, and only then calls each plugin's `main` in that same order.
  - It keeps every `nn::ro::Module` and the registration info alive for the whole process. A code comment explains why: freeing them left dangling list nodes in nn::ro that corrupted a saved return address on the next module load or unload.
  - It records each plugin's address range, so its crash reports can name the plugin.

## 2. Plugin conflicts: two plugins, one function

- **Two plugins hooking the same function is the most-cited crash cause, and the experts treat it as unsupported:**
  - WuBoy: you can't, or shouldn't, hook the same function more than once. When each moveset hooks `get_param_float` separately, the game "eventually" crashes in it, because it runs tens of times per frame per fighter. C# pointed the asker to Param Config's single shared hook instead (#fighter-code-editsss 1/2025). **E.**
  - HDR and Param Config hook the same functions and are incompatible (CorbataLM, #mod-help 8/2026; C# 4/2026). **E.**
  - Hooking the same function as another plugin, or cloning the same article twice, crashes (C# 2/2026). **E.**
  - Hooking the functions HDR hooks means the game will likely crash at some point (WuBoy 12/2025). **E.**
  - Two mods hooking the same function crash even though ACMD edits have a priority system (PhazoGanon 1/2024). **E.**
- **The one exception:** replacing ACMD or status scripts, where the plugin that loads first wins; anything else either does not apply or crashes (WuBoy 6/2023). **E.**
- **Load order and signature damage:** Two plugins hooking one draw function: the latency plugin "wins the race" by loading first in alphabetical order (GoldMario777, #mod-help 10/2024). Hooking a function overwrites its first bytes, so a later plugin that finds the function by name or byte pattern fails to hook it; TNN agreed (#mod-help 10/2024). **E.** On ozone the plugin order is the directory order (see §1). **G.**
- **Mod folders** load in alphabetical order, so a folder named zGoku loads last (GoldMario777 7/2024). **E.** A plugin.nro inside a mod folder behaves the same as one in skyline/plugins once boot is done, but its load order may differ, and a mod folder can hold only one plugin.nro (GoldMario777 10/2026). **E.**
- **Inline hooks:** with several plugins inline-hooking one address, Skyline has "no well-defined behavior" and may crash. skyline-ex was designed to chain them, saving and restoring registers around each hook (blujay, #dev-discussion 9/2022). **E.** Skyline itself allows one hook per function, which is why acmd_hook and nro_hook exist as multiplexers (genwald, Ayerbe 2020). nro-hook-plugin exists so that several plugins can all hook NRO load. **E.**
- **A hook on common code affects every fighter:** a moveset that hooks something shared can crash vanilla characters, for example Mario's fireball (Devory, #modding-discussion 9/2026). **U.**
- **Exported-symbol name collisions, -Bsymbolic, and "original! unwrap None" panics:** searches found no discussion of any of them. **G.** (§9 below covers what the second search found.)
- **nro-hook-plugin history (GitHub):** 0.3.0 stopped forcing non-lazy binding, which had crashed games after about 2 hours. 0.4.0 lets other plugins turn BindNow on through an exported function, "fixes compatibility with Smashline mods".
- **Reading files in `main()`** is unreliable; spawn a thread and store the result in globals, as the Training Modpack does (jugeeya, #dev-discussion 7/2026). **E.**

## 3. CSK on 13.0.5

- **Still no official release.** The only 13.0.5 build is the one Coolsonickirby pinned in #modsharing on 9/15/2026 (`libthe_csk_collection.nro`), posted before he had written a changelog or tested every feature. Users still say on 10/21 that it is not officially out (Timerin). **E/U.** The 10-21 notes call it 5.0.7; users call it "5.0.7" and "the 13.0.5 beta".
- **Reports against it (all U, unresolved):**
  - Boot crash with zero mods: a data abort in `nn::fs::ReadFile` on a null file handle, called from CSK. An archive-bit fix did not help ($crooge, #mod-help 10/2/2026). The same user found that 13.0.5 builds of several movesets (Tetrimino, Mega Man X, Herobrine, Conker) crash at plugin `main` without CSK.
  - VS-screen crash on the Knuckles moveset after updating CSK (10/13).
  - Infinite load with a c00 TOTK Ganon mod (10/11).
  - The stage-redirection flag panics (Hydro, 9/22).
  - Costume names broke after updating plugins for 13.0.5 (lacystyle, 9/19).
- **An echo slot made through the CSK API shares the base fighter's voice lines in the same match**, Dr. Mario in that case (AquaticMinez, #fighter-code-editsss 10/2026, unanswered). **U.**
- **Multiple ui_chara_db files conflict:** another mod's ui_chara_db scrambles the order set in CSS Manager (CorbataLM, #mod-help 8/2026). Reslotter regenerates ui_chara_db every run, so several reslotted mods for one fighter conflict (CorbataLM 7/2026). ui_chara_db's `nXX_index` beats xmsbt names (Reye 9/2026; CorbataLM 10/2026). **E.**
- **CSS Preserve on 13.0.5 does not keep c08+ slots** when returning to the CSS (from the SSS, the rules screen or results); c00–c07 are kept (Devory, #modding-discussion 10/2026). **U (author).**
- **FAQ thread "The CSK Collection"** (Blaze240 3/2024): most features are switched on by `.flag` files in `ultimate/mods/<mod>/flags`. The one-slot-victory flag sits in the ultimate root, and `victory.toml` maps themes per costume (`costume_X`), per victory animation (`j02winX`), or both (`j02winX_c0Y`). **E.**

## 4. Fighter-specific systems

Most systems in TROUBLE-MOVES.md have **no community recipe** at all. Searches for Steve's materials, Min Min's ARMS, Inkling's ink, Pyra/Mythra, Pokémon Trainer, Luma and Sora moves on other bodies found nothing beyond what the 10-21 notes have. **G.** What was found:

- **Little Mac's KO meter:**
  - Setting the meter through WorkModule changes the value, but the HUD only redraws on the next hit (PhazoGanon 9/2023).
  - Scythe found the UI-update function the game calls, "for lots of fighters" (then at 0x68cd80); its second argument is the meter value. Coolsonickirby decoded its first argument: a per-entry pointer from a singleton, plus 0x41e4 (#fighter-code-editsss 9–10/2023). **E.**
  - PhazoGanon's later constant `LITTLEMAC_UI_UPDATE_INTERNAL_OFFSET = 0x68cda0` was reused by Spooky Daniel B in 10/2026. **U** as to version.
  - When the KO Uppercut is moved to down special, Mac unlocks the Z axis and faces the camera (Maraca 10/2026, unanswered). **U.**
- **Robin:**
  - "Always start with the Levin Sword" can be done with a single NOP patch in main (PhazoGanon 8/2024; old-version offset). **E.**
  - The dumped scripts for Levin moves fail to build because of sword-throw and battle-object calls (Kayden21 8/2024). **U.**
  - AParticularUser's "Robin Improved" (GitHub AParticularUser/smashline_robin_improved; GameBanana 383420) adds passive recharge of spells and the Levin Sword, and is the only public reference for carrying the uses over. **U.**
- **Joker:** The WuBor Patch removes the Rebellion Gauge (WuBoytH/The-WuBor-Patch, jack/frame.rs; Lily, 10/2023). Once full, the gauge works as a timer rather than levels (10/2023). **E/U.**
- **Hero:** Lily replaced `FighterSpecializer_Brave::add_sp` to change MP gain (2/2024, already in the 10-21 notes).
  - A custom Hero final status left fighters unable to respawn (leiadog11 10/2026, unanswered). **U.**
  - A cheat exploits that the spell RNG advances every frame (GoldMario777 10/2026). **E.**
- **Kirby:**
  - Whether his neutral special is vanilla or not, Kirby goes looking for every copy-ability file at load, for as long as it takes (C# 2/2026). **E.**
  - Copying a modded moveset crashes (lacystyle 9/2026, unanswered). **U.**
  - PR #87 is the first route to Kirby using cloned articles (§1).
- **Pyra/Mythra and Pokémon Trainer:** their swap code is one family. FIGHTER_KIND_LIGHT/FLAME are slot-table IDs like FIGHTER_KIND_ICE_CLIMBER, and the same holds for Trainer's Pokémon (C/IdleClimber, #modding-discussion 8–9/2026). **U.**
- **Ice Climbers:** Lily cracked the hashes of Popo's partner `notify_event_msc_cmd` functions (is_exist_partner, get_partner_status, get_partner_situation, set_partner_lr, check_partner_length) and added them to param-labels (#fighter-cpu-edits and #tool-updates 10/2026). **E.**
- **Min Min:** on a moveset over Min Min, `set_costume` slotting applied to `tantan` but not to `tantan_punch1/2/3`, which stayed shared with the vanilla slots (SNG 4/2026; C# called him a pioneer). **U.**
- **HUD meters:** HDR has a MeterModule, a VarModule (per-instance variables that replace WorkModule), a ParamModule and an InputModule; all are public in HewDraw-Remix (blujay, #ult-modding-community 5/2023). **E.** KillzXGaming's LayoutStudio, a new cross-platform layout editor, was announced 8/2026 and is due in October (#tool-dev, #ui-edits). **E.**
- **CPU AI is keyed to the host:** Paper Mario on an Olimar body leaves CPUs pressing B forever, waiting for a Pikmin that never spawns (Devory 7/2026). WuBoy: CPU AI is complicated and has no good framework (9/2026). nozzly can target CPUs by entry or colour ID and plans to recognise custom fighters by their marker files (#fighter-cpu-edits 6/2026). **E/U.**

## 5. Cloned articles and weapons

- **Article ID one past the vanilla count crashes:** with Simon's axe cloned onto Peach (4 vanilla articles), ID 4 crashed just before spawn and IDs 5+ spawned nothing (Yserros 9/2026, no answer seen). **U.** This fits the PR #87 change to returned generate IDs. **G.**
- **Spawn position** comes from the article's vtable or spawn function; the Smash Modding Academy "Helpful Article Helpers" lesson (smash-academy.vercel.app) covers repositioning (C#, dbs 9/2026). **E.**
- **Weapons' on-hit vtable** gives the opponent through the collision log; `CheckAttack` does not run on weapons (mRama, PhazoGanon, WuBoy 9/2026). **E.**
- **Weapon struct:** the `is_penetration` bool sits at weapon+0x90; Ghidra shows `article.field_0x28` because its Weapon struct is incomplete (PhazoGanon, WuBoy 10/2026). **E.** WuBoy's 13.0.5 main on his Ghidra server documents every fighter and weapon vtable (10/2026). **E.**
- **Getting every vtable function at once:** PhazoGanon and IncrediblePlays have a method that returns every fighter and weapon virtual function from a single call, published as get_agent_virtual_function on the Smash Modding Academy site, so fewer offsets need updating (9/2026). **E.**
- **Grabs, and "cargo" grabs where the grabber moves, are the hardest moves to port** (PhazoGanon, GoldMario777 9/2026). **E.**

## 6. Effects

- **New tools:**
  - **Common-Leap/Visionary** (GitHub): a desktop editor for most fighter data, with a GUI effects editor and an optional in-game connection plugin. Users call it finicky, and its plugin side works on 13.0.4 only (splidgesplodge, shun_one 10/2026). **U.**
  - KillzXGaming teased an effect tool after LayoutStudio with full editing and emitters from scratch (#effect-edits 9/2026). **E.**
- **Switch Toolbox corrupts some `.eff` recolours** (Samus's P_SamusGBeamLightning flare 1, Link's sword glow); EffectConverter or Visionary edits come out clean (shun_one 10/2026). **E.**
- **One Slot Effects:**
  - Sword trails need `tex_<fighter>_sword2.nutexb` in the slot and in config.json, or the trail renders with holes (shun_one 10/2026). **E.**
  - OSE is Wi-Fi safe (shun_one 9/2026). **E.**
  - An outdated OSE on 13.0.5 panics with `Utf8Error` at its src/lib.rs:243 (breath 9/2026). **U.**
- **EffectConverter versions:** 1.6 is the one for transplanting; 1.9 dumps a more detailed EmitterData.json (HotboxModule 2/2026). **U.**
- **Adding new textures to a `.eff`** means naming the BNTX texture by its hash40 and matching the emitter's sampler texture ID (guarrazo, pinned 9/2025). **U.**

## 7. Sounds

- **Correction to 10-21:** the community does have a bank-growing tool. **blu-dev/smash-audio-append** "adds entries to both the NUS3Bank files and soundlabelinfo.sli" (linked by TNN and zrksyd 2021). It needs an existing comparable entry to copy (WuBoy 2/2023). Adding announcer calls means appending to the NUS3BANK (zrksyd 7/2024). Users hit errors with it (6/2025) and asked where `nus3append.py` lives (6/2026). **E.**
- **Other tools pinned in #audio:**
  - Mass Audio Adder/Appender (GameBanana tools/17979) adds entries to `.nus3audio`.
  - The NUS3AUDIO Duplicator (tools/6870) makes per-slot voices.
  - The NUS3BANK Batch Entry Volume Editor (tools/18220).
  - simple-nus3audio-gui (tools/8340).
  - Pinned advice: SFX and voices should be mono (anicca 7/2026). Replacing voice or SFX is Wi-Fi safe (Pacil). **E.**

## 8. Packaging and versions

- **info.toml is only metadata** for ARCropolis's mod manager: name, category and description, alongside preview.webp (TNN 1/2026; GameBanana tutorial 14850). A duplicated key, such as category declared twice, breaks it (GoldMario777 7/2025). plugin.nro, info.toml, config.json, PRCXML and PRCX are exempt from ARCropolis's file-conflict check (TNN 7/2025). **E.**
- **Where a plugin goes:** a plugin that needs no assets goes in `skyline/plugins`; one that ships assets goes in `ultimate/mods/<mod>` with its info.toml (C/IdleClimber 10/2026). **U.**
- **The "1305.marker" convention** (the user drops a marker in the fighter's UI folder to pick 13.0.5 offsets) conflicts between mods that both use it (Northern Verve 9/2026). **U.**
- **ARCropolis:** builds after 4.0.9 run only on 13.0.5. The 4.0.10 betas cut boot times sharply by porting Stratus code (TNN, Spooktendo, GoldMario777 9/2026). WuBoy: ARCropolis can't target several game versions at once, because its offset searches aren't consistent across versions and it hooks fragile code (#mod-help 9/2026). **E.**
- **smashline:** v1.6.7 runs only on 13.0.5 (GitHub release notes). Builds that use offset hooks need updating for every game update (Nano 9/2026). **E.**
- **Offset searching:**
  - TNN's template is ThatNintendoNerd/stage_config `src/offsets.rs`. `memchr::memmem::find` cut 1.5 s off one of his plugins' searches (TNN 11/2025, 3/2024). **E.**
  - asimon-1/smush-offset-locator (CPU_1, #tool-dev 9/2026) fuzzy-matches old offsets into new binaries. **E.**
  - Mowjoh's public Ghidra server is at 188.62.6.73:37500 (Ghidra 12.1.4 since 10/9) (#tool-dev). **E.**
- **SSBU-Dumped-Scripts has a `beta` branch,** 10 commits ahead of main (GitHub), with "else if adjustments" (9/4) and "loop shenanigans" (10/8). WuBoy pointed users to it for fixes (10/2026). It may address the lost-loop and lost-condition problems noted in our memory. **G.**

---

## 9. Hook name collisions and "unwrap on None" panics (follow-up search)

- **No one in the server has described two plugins colliding on an exported symbol or hook name.** Searches for `set_chara_color_ui`, symbol, export, no_mangle and -Bsymbolic found no collision reports. **G.** What did turn up:
  - **`set_chara_color_ui` comes from Coolsonickirby's own public examples.** In 10/2022 he posted three small sample plugins in #modding-discussion, #quick-questions and #ult-modding-community, each defining `#[skyline::hook(offset = 0x3237820)] fn set_chara_color_ui(...)` (old-version offset). Those snippets are where that symbol name comes from, so any plugin built from them carries it, while CSK hooks the same function itself. **E** (author) **/ G** (inference).
  - **Standalone copies of CSK features crash next to CSK.** CSK bundles them, so both copies hook the same functions. Removing `libcss_slot_redirection.nro` fixed a CSS crash; GoldMario777: slot redirection is part of the CSK Collection now, and the old standalone version doesn't work on 13.0.2 (#mod-help 9/2024). "lib unlock" next to CSK crashed on pause (lobyte 10/2024). A stage plugin hit offset errors alongside CSK (7/2025). **E/U.** A roster plugin that copies CSK's CSS or colour code into its own NRO is in the same position.
- **Known "Option::unwrap() on a None value" panics, with meaning:**
  - CSK at `src/extras/redirection/mod.rs:55`: the "rare stage redirection issue", cause unknown; the only fix is to leave the feature off (it is opt-in by flag in current builds) (CorbataLM, #mod-help 7/2026). **E.**
  - CSK at `src/api/prc.rs:606` and `:657`: a mod using CSK's PRC API, found by removing mods (4/2024, 8/2024, 2/2025). **U.**
  - `src/lib.rs:69:40` with error 2-0069, right after a game update: outdated plugins (GoldMario777 9/2026); one user traced it to stage-alts-2 on 13.0.4 (7/2025). **U/E.**
  - smashline at `src/api.rs:179` (6/2025): unresolved. **U.**
  - smashline aborting on match load with Little Mac (PhazoGanon 10/2023). **U.**
  - Luigi's zair `game_aircatch`: a known smashline unwrap panic, fixed in PR #87 (§1). **E.**
- **Training-mode crashes:** stages that use directory addition crash in Training (Angst, #stages 9/2024). Training crashes on the new ARCropolis (VB3 9/2026) went unanswered. No report blames a hook collision for a Training crash. **U.**

## 10. Fighting-game inputs on other bodies (command checker at global_table[0x3C])

### The recipe, and what breaks it

- **Turn on `FIGHTER_INSTANCE_WORK_ID_FLAG_CAN_SPECIAL_COMMAND`, or the cat4 flags never fire on a non-FGC fighter** (WuBoy 4/2022, 6/2024). **E.** The checker lives in `global_table[0x3C]` (CHECK_SPECIAL_COMMAND) and reads cat4 from `global_table[0x23]`. WuBoy: "CHECK_SPECIAL_COMMAND is where it checks for all motion inputs" (6/2022). **E.**
- **Where the flag is set matters.**
  - On Bayonetta, the flag turned itself off at once when set in smashline 2's `on_start`. WuBoy: smashline 2's on_init and on_start "don't work like in smashline 1", so setting the flag there "will do nothing". PhazoGanon's inputs only worked once he set the flag from a per-frame opff (#fighter-code-editsss 6/2024). **E.**
  - Later reports (1/2025 Mewtwo, Lily's 8/2025 episode code) set both the flag and the checker in `on_start` and it worked. **E.**
  - Safest reading: assign the checker in on_start and **re-assert the flag every frame**. **G.**
- **The checker assignment crashes in debug builds.** `global_table[0x3C].assign(...)` crashed before the match (Mewtwo, 1/2025) and on Wolf (sharlot, Ryujinx, 8/2025). Both were fixed by building with `cargo skyline build --release`. Lily hit the same crash while recording her episode, and WuBoy's first question was whether she used --release (8/2025). **E.**
- **The checker should return a bool.** Return true right after `change_status`, false at the end, and gate each input on `is_enable_transition_term(CONT_SPECIAL_*_COMMAND)` (WuBoy 1/2025; Lily's episode 45). **E.**
- **Lily's episode stores a "this was the command version" flag in work ID 0x200000E2** on Wolf and reads it in the status (GitHub, `LilyLavender/ssbu-mod-workshop/episode45/mod.rs`). That ID is only free on Wolf. Pick IDs past the host's WORK_ID_*_TERM (GoldMario777 9/2026, §misc). **E.**
- **On a body that already owns a checker** (Terry, and presumably Ryu, Ken, Kazuya):
  - A replacement checker never ran (snazzypants73, 1/2026, unanswered).
  - Turning the flag off alone changed nothing; turning it off and installing a checker that returns false froze the game (Yolarr, Terry, 9/2024).
  - Kazuya's on-death vtable calls `ControlModule::ResetSpecialCommand` and clears several flags (games [MTFS] 6/2026), so FGC bodies reset command state on death and a non-FGC body does not. **U.**
- **Command inputs on Kirby crash before the match** (Winnie Xi Pooh 8/2026, unanswered). **U.**

### Do Kazuya's flags fire on other fighters?

- **Yes, at least one does.** PhazoGanon used `FIGHTER_PAD_CMD_CAT4_FLAG_COMMAND_6N6` on Bayonetta for an aerial dash attack. It registered nothing until CAN_SPECIAL_COMMAND was set per frame, then worked; Father Of Egg confirmed the flag fired on his end (#fighter-code-editsss 6/2024). **E/U.**
- **6N6 and 4N4 are not Kazuya-only:** black_calculus saw them on Ryu/Ken in 2019. **E.**
- **Electric/Wind God Fist, crouch dash, 623STRICT/623A/623NB, the numpad COMMAND_1..9:** nobody reported porting them to another fighter. Kazuya has a transition term for crouch dash but none for the other inputs, and the question of what drives them went unanswered (OneDriveIsn'tSignedIn 7/2024). **G.**
- **Lily's input list** (GitHub, `episode45/CommandInputList.md`, by black_calculus and Lily with WuBoy's help) maps every cat4 flag to its input:
  - Kazuya: 6N6AB 656A, 623NB crouch dash, 323CATCH Gates of Hell, 623A Wind God Fist, 623STRICT EWGF, 623ALONG and 623BLONG Dragon Uppercut and Rage Drive.
  - Notes: all of them can be input in the air, and "ones with back inputs typically don't work well for characters without autoturnaround".
  - **The numpad COMMAND_1..9 flags are marked "need testing".** **E.**
- `special_command_623_step`, `reset_special_command_individual` and Kazuya's `special_command_stick_range` params were never mentioned anywhere in the server. **G.**

### Auto-turnaround

- **Auto-turnaround has to be programmed by hand on a non-FGC body;** there is no switch to enable it (WuBoy 2/2023). **E.**
- C#'s recipe (9/2023):
  - The facing direction is in `FIGHTER_SPECIAL_COMMAND_USER_INSTANCE_WORK_ID_FLOAT_OPPONENT_LR_1ON1`.
  - It can be 0, and then you must not update lr or rotation.
  - In opff, check the status, then update PostureModule lr and rotation. **E.**
- The FGC fighters' auto-turn is a FighterSpecializer function: `FighterSpecializer_Demon::update_opponent_lr_1on1` (Lily 6/2023). skyline-smash added a shared `update_opponent_lr_1on1` in 5/2026 and dropped `FighterSpecializer_Ryu::updateopponent...` (#tool-updates webhook, jobrien97). **E.**
- **Whether OPPONENT_LR_1ON1 is ever written on a non-FGC fighter was never discussed.** If the game only fills it for FGC kinds, a non-FGC body would read 0 and would need the specializer call. **G.**
- Auto-turn follows the host kind: a Terry-based moveset on c08 still auto-turns (Yack 5/2025, in 10-21). Auto-turn and Training save states "don't mix well" (GoldMario777 7/2023). **U/E.**
- **Input buffer length:** never discussed. **G.**

---

## Most useful for the builder

1. **Plan for the smashline PR #87 merge, due within about a week of 10/16.**
   - Action: build the generated plugin against the `cloning-experiments` branch now, on the test card.
   - Switch to `clone_weapon(fighter, name, base_kind, original)` and keep the returned `generate_id` and `weapon_id` instead of `vanilla_count + returned index`.
   - Re-test pocketing and Kirby. The PR fixes the non-owner spawn crash, which may lift the "unpocketable" restriction (TROUBLE-MOVES decision 17).
   - Name every cloned article uniquely per build (`<fighter>_<article>cloned` plus a builder prefix), because the merged smashline panics on same-name clones from two movesets.
2. **PR #87 requires ozone.** Action: add ozone to the required-dependency list and the install text, and read ozone's `crash_report.txt` when debugging; it names the plugin and offset. Ozone loads plugins in directory order with BindNow, mapping all of them before any `main` runs, so the builder must not assume alphabetical load order on ozone.
3. **Never hook a function another common plugin hooks.** Experts treat duplicate hooks as a guaranteed eventual crash (WuBoy on get_param_*, C#, CorbataLM on HDR vs Param Config, GoldMario777 on load order and broken signatures).
   - Action: audit the generated plugin's hooks against CSK, Param Config, HDR, the Training Modpack and Rat of Doom's plugin.
   - Move per-slot stat changes onto Param Config's API, and anything colour or CSS related onto CSK's API, instead of the builder's own hooks.
   - Kind-gate and costume-gate every global hook, since common hooks also run for vanilla fighters.
4. **Fighting-game inputs.** Action:
   - Ship release builds only (a debug build crashes on the 0x3C assign).
   - Set CAN_SPECIAL_COMMAND every frame as well as in on_start.
   - Return a bool from the checker, gating each input on `is_enable_transition_term(CONT_SPECIAL_*_COMMAND)`.
   - Store the command-version flag in a work ID past the host's TERM.
   - Refuse hosts that already own a checker (Terry, Ryu, Ken, Kazuya) and Kirby.
   - Offer back-input specials (214, 41236, power geyser) only with an auto-turnaround, written from OPPONENT_LR_1ON1 or the update_opponent_lr_1on1 specializer, and never update lr when the value is 0.
5. **Kazuya's command attacks:** 6N6-style flags are confirmed to fire on another fighter once the flag is on, but nobody has tried EWGF/623STRICT, crouch dash or the numpad flags. Action: if TROUBLE-MOVES decision 9 goes ahead, run one console test of 623STRICT and COMMAND_2 on a Mario body before building more.
6. **CSK on 13.0.5 is an unreleased beta with open boot, VS-screen and stage-redirection crashes.** Action: never turn on CSK's stage redirection; detect the CSK build at runtime; keep the no-CSK route working (memory: native.rs), because some users can't run CSK at all.
7. **Don't ship a ui_chara_db,** and don't copy CSK features into the roster plugin. Another mod's ui_chara_db scrambles CSS Manager order, and standalone CSK features crash next to CSK. Action: add CSS slots only through CSK's API or the roster plugin, and check that Rat of Doom's plugin doesn't bundle a copy of slot redirection or color-UI hooks.
8. **Version support:** ARCropolis and smashline builds now run on exactly one game version. Action: offset-search with TNN's `offsets.rs` pattern and `memchr::memmem`, use asimon-1/smush-offset-locator when moving to the next version, and use WuBoy's documented 13.0.5 vtables instead of hand-found offsets. Don't use a user-placed marker file; two mods' markers conflict.
9. **Sound:** blu-dev/smash-audio-append already grows banks and soundlabelinfo.sli. Action: compare its output with tools/nus3bank.py on one fighter (tone indexes, GRP/DTON handling) before claiming the builder's tool is unique; ship mono SFX.
10. **Effects:** Action: edit `.eff` files only with EffectConverter (joobert v1.10) or Visionary, never Switch Toolbox, which corrupts some emitters. With One Slot Effects, also copy `tex_<host>_sword2.nutexb` into the slot and config whenever sword trails change.
11. **Dumps:** WuBoy's SSBU-Dumped-Scripts `beta` branch is 10 commits ahead, including "else if adjustments" and "loop shenanigans". Action: diff the beta against the dumps the builder ports from, especially looping scripts and `is_flag` conditions, before trusting the lost-loop and lost-condition workarounds.
12. **CPU AI follows the host,** so a ported moveset can leave CPUs stuck (Olimar host). Action: warn on hosts with companion-driven AI (Olimar, Rosalina, Ice Climbers, Pyra/Mythra) and treat CPU behaviour as untested.

## Contradicts or refines the 10-21 notes

- **10-21 §4:** "Nobody in the server described growing a bank with new labels. Our nus3bank-growth tool is ahead of the community." **Contradicted.** blu-dev/smash-audio-append (2021) appends to `.nus3bank` and soundlabelinfo.sli; it needs an existing comparable entry and has had user errors. Ours may still be easier or more complete, but it is not the first.
- **10-21 §3:** the clone_weapon form and the `static mut ID += clone_weapon(...)` pattern are **about to be obsolete.** PR #87 returns `generate_id`/`weapon_id`, gives clones unique weapon IDs, and fixes the pocket and Kirby crash whose cause 10-21 recorded (the clone sharing the original's ID).
- **10-21 §3:** "Kirby cannot receive cloned articles" is **refined:** after PR #87 he can, once whitelisted with the new `whitelist_kirby_copy_article(kind, generate_id)`.
- **10-21 §3:** the instance cap for clones (`update_weapon_count` works only on vanilla articles) is **explained:** clones copy an unmodified descriptor, and the PR moves `update_weapon_count` to `(kind, generate_id, count)`.
- **10-21 §6 dependency list:** **add ozone** (it replaces Skyline's subsdk9). TNN recommends it to every crashing user, and PR #87 requires it.
- **10-21 §2 command inputs:** **refined:**
  - Build with --release, or the 0x3C assign crashes.
  - The flag may need re-asserting per frame (smashline 2 on_start caveat).
  - A Kazuya flag (6N6) is confirmed working on Bayonetta.
  - Lily's list marks back inputs as poor without auto-turnaround and the numpad flags as untested.
  - Auto-turnaround: a recipe now exists (OPPONENT_LR_1ON1 and update_opponent_lr_1on1).
- **10-21 §7:** "CSK 13.0.5 build pinned 9/14" stands: **still no release on 10-22.** Newer reports: a boot crash in `nn::fs::ReadFile`, VS-screen crashes, and costume names.
- **10-21 §1:** the HUD-meter picture is **refined:** the KO-meter UI update is a shared function with a decoded argument layout, and HDR's MeterModule is public.
- **10-21 §5:** "Most authors hard-code offsets" stands, with two additions: WuBoy says ARCropolis cannot be multi-version by design, and asimon-1's offset locator now exists.
