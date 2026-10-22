# SSBU modding Discord research (2026-10-21)

Source: the "Smash Ultimate Modding Hub" server (447823426061860879), read-only, via Discord search and pinned messages. Main channels: #fighter-code-editsss, #mod-help, #quick-questions, #effect-edits, #audio, #modsharing, #modding-discussion, #ult-modding-community, the #faq forum, and #tool-updates.

Confidence key: **E** = stated by an experienced, recognised modder or tool author (WuBoy, blujay, TNN, mRama, C#, GoldMario777, CorbataLM, Lily λ, PhazoGanon, Coolsonickirby); **U** = a user report, not confirmed; **G** = a guess, or an unanswered question.

---

## 1. Porting moves that depend on a fighter's own system

- **Nobody ports another fighter's meter; the usual route is to pick the host whose meter you want.** Movesets built on Terry keep the GO meter and the Buster Wolf inputs (konk, #quick-questions, 10/2023). Movesets on Kazuya keep his command inputs, his rage, and his auto-turnaround unless you hook them away, at some risk of conflicts (C#, #fighter-code-editsss, 7/2026). **E/U.**
- **Every fighter HUD gauge lives in one shared file, ui/layout/info/info_melee/info_melee/layout.arc.** That covers ink, Steve's materials, GO, the Rebellion Gauge, MP, and Limit. It is shared UI and cannot be split per slot, and mods that edit one gauge can break another (#quick-questions 1/2022; TNN, #mod-help 7/2025; Blaze240 2023). **E.**
- **Custom meters exist only in HDR.** It uses a skyline hook that draws images from a modified layout.arc, plus its own meter and UiManager classes. Nobody has a reusable recipe for it (auggiethecat, #fighter-code-editsss 12/2025). One modder made a global meter with an inline hook on the HUD update at 0x138a710, skipping some game modes through a mode word at text+0x53050f0. Both offsets depend on the game version, and assets crashed the Local Wireless waiting room (DECEPTICON, 8/2025). **U.**
- **Kirby copy abilities only work when the source fighter's NRO is loaded,** meaning that fighter is in the match. Starting a match with an ability would need a FighterSpecializer function nobody has implemented (HotboxModule, C#, #fighter-code-editsss 7/2026). Kirby copying a modded moveset (Hong Meiling, Vegeta) crashes on 13.0.4 (lacystyle, #quick-questions 9/2026, unanswered). Kirby cannot receive cloned articles: it crashes or spawns nothing (C# 4/2024; mRama 4/2024). **E.**
- **New fighter kinds break per-kind tables:** ROB's gyro, Dark Samus's victory screen, Kirby's hat table, and Inkling's ink. A Kirby echo worked only when another fighter without a hat entry was in the match, such as Giga Bowser (VernonViper and C/IdleClimber, #smush-talk 8/2026). **U.**
- **FighterSpecializer functions** are the functions in main that hold per-fighter mechanics: Hero's add_sp, Joker's add_rebel_gauge, Luigi's delete_plunger, and so on. They take `app::Fighter*`, never `L2CFighterCommon` (WuBoy 2/2024). If skyline-smash lacks one, declare it extern with its mangled link_name (PhazoGanon 1/2026). Calling one on the wrong kind is unsafe (inferred). Lily replaced `FighterSpecializer_Brave::add_sp` to change MP gain, but adding play_se inside it crashed (2/2024). **E.**
- **Steve:** only fighter/pickel/model (natively) and the .eff (through One Slot Effects) can be one-slotted (TNN 4/2026). **E.**

## 2. Command inputs on fighters that lack them

- **Recipe (E: WuBoy 6/2024; Lily λ 11/2023, taught in her Workshop episode on special commands; repeated by imod_commission 1/2025):**
  1. In agent init, turn on `FIGHTER_INSTANCE_WORK_ID_FLAG_CAN_SPECIAL_COMMAND`. Without it, cat4 flags never fire on a non-FGC fighter.
  2. Assign your own function to `global_table[0x3C]` (CHECK_SPECIAL_COMMAND) with `.assign(&L2CValue::Ptr(f))`.
  3. In that function, read `global_table[0x23]` (CMD_CAT4) or `ControlModule::get_command_flag_cat(boma, 3)`, test `FIGHTER_PAD_CMD_CAT4_FLAG_*_COMMAND`, gate on `is_enable_transition_term(CONT_SPECIAL_*_COMMAND)`, then change_status and return a bool.
- **Builder note:** use `.assign()` on the table slot, never `table[i] = L2CValue`. That matches our own globalTable finding (memory: L2CValue is 24 bytes, the engine slot is 16).
- **Pitfalls:** Lily's first attempt left the B button dead and froze the game (11/2023). On a Terry host, the custom checker never ran because Terry already assigns one (snazzypants73, 1/2026, unanswered). Command inputs on Kirby crashed before the match (8/2026). **U.**
- **Auto-facing:** no recipe surfaced. It follows the host kind: a Terry-based mod on c08 still auto-turns (Yack 5/2025). **G.**

## 3. Items and articles from absent fighters

- **Fighter-specific items need their owner loaded.** `have_item(ITEM_KIND_YOUNGLINKBOMB)` on Link, with Young Link absent, crashed the moment it ran. The advice was to load a Young Link, for example as a CPU (Loaf, Claude, WuBoy, #fighter-code-editsss 10/2022). WuBoy noted that Link's bomb comes from `ArticleModule::generate_article_have_item`, and that article IDs are per owner. **E (hedged by WuBoy).** Link's bomb is an *item* (item/linkbomb), not a fighter article (TNN 1/2024). Common items, assist trophies, and boss items do work with `have_item`; assists need `born_item` to hatch (ALEX 2/2026). A Pac-Man bell given by have_item came out half size (7/2024).
- **clone_weapon(src_kind, *WEAPON_KIND_X, host, new_name, use_original):**
  - **The bool:** when true, smashline loads the source fighter's NRO alongside the host so the original weapon code runs (blujay, 11/2023). **E.** In practice true causes infinite loads, so use false (dbs 8/2026; ALEX 12/2025: the slingshot's code refers to Villager's bullet). With false you write the weapon's statuses and ACMD yourself (mRama 12/2025; PhazoGanon pinned a hand-translated Mario fireball, 5/2024). **E.**
  - **Return value:** it returns an ID starting at 1. Keep `static mut ID: i32 = <vanilla article count of the host>` and do `ID += clone_weapon(...)` inside install, instead of using a const. Consts break when another plugin clones onto the same host (mRama, pinned 12/2024). **E.**
  - **Other requirements:** the article name in config.json and in the mod folder must match the 4th argument (mRama 12/2025). You also need a vl.prc param list entry, new_dir_files for model/<article>/c00 and motion/<article>/c00, and a transplant of every fighter-specific effect the article calls (mRama's pinned guide, 4/2024). **E.**
- **Known article crashes (E unless marked):**
  - Most DLC articles crash when cloned, and some hosts cannot take extra articles, Snake for one (C# 12/2023).
  - Any host with 10 or more articles likely crashes (PhazoGanon 7/2025). Cloud's Beam Blade cannot be cloned (mRama).
  - Cloning the same article twice, or hooking the same function twice, crashes (C# 1/2026).
  - A smashline crash during article setup means the moveset was built against an older smashline that predates the article-setup breaking change, which arrived around 9/2024 when the argument became an i32 (GoldMario777 9/2025).
  - **Villager/Isabelle Pocket:** almost all crashes happen when the cloned article is *thrown back*. The clone shares the original weapon's ID, so the game loads the original article's files (WuBoy, #fighter-code-editsss 7/2026). Movesets disable pocketing (see the lib_paramconfig readme) (Banshee 6/2026; CorbataLM 10/2026).
  - **Instance cap:** cloned Mario fireball plus Dr. Mario capsule gave only 10 instances. Smashline can raise a weapon's spawn limit "to a degree", but VernonViper could raise it only on a vanilla article, not on a clone (10/2026). **U/E.**
- **Articles whose own code spawns further articles:** no direct discussion found. smashline v1.1.2 fixed crashes for articles with variants (pickel_stuff, Olimar's Pikmin) (WuBoy, pinned 2/2024).

## 4. Sounds and effects

- **Sound:**
  - Added slots must ship .nus3audio, .nus3bank, and .tonelabel; none can be skipped (GoldMario777, #mod-help 10/2026; VernonViper 10/2026).
  - The nus3bank must not be listed in config.json (CorbataLM 8/2026).
  - The nus3bank holds per-tone volume and parameters; a tone missing from the bank plays muted (CorbataLM 8/2026).
  - To give one fighter another's SFX, the advice is an ARCropolis audio patch file (C# 6/2026). That means renaming the .nus3audio to .patch3audio so ARCropolis merges it, but it edits *existing* entries and cannot add new ones (joob 9/2025; JD 9/2025). See the ARCropolis wiki page "NUS3Audio-Patching-(Features)"; the patcher exe link is dead (6/2025).
  - Nobody in the server described growing a bank with new labels. **Our nus3bank-growth tool is ahead of the community.**
  - Tools: Nus3bank-volume-GUI (gamebanana.com/tools/6998), and VernonViper's "json slotter" (#mod-testing 9/2026). **E/U.**
- **Port the expression ACMD too.** Without it you lose rumble and IK, and visibility calls that use fighter-specific hashes may fail (C# 6/2026). **E.**
- **Effects:**
  - Smashline 2 transplant layout: `effect/fighter/<host>/transplant/<donor>/ef_<donor>.eff`, listed in config.json. One Slot Effects says it is fully compatible with transplanted effects, but only with the official smashline release. **E.**
  - **Recurring unsolved bug:** transplanted effects appear on some alts only (c08 yes, c09–c11 no; Dr. Mario to Luigi worked reliably on the first costume only) (Sambo 12/2024 and 2/2025; Nifty 9/2025). **U.**
  - C# calls transplanting "not recommended" and suggests merging emitters into the host's .eff instead (3/2026). One exception: Rosalina's Final Smash background worked transplanted but not merged (8/2025).
  - **Tools:** EffectConverter / EffectLibrary (KillzXGaming/EffectLibrary). The joobert/EffectLibrary v1.10 fork (5/2026) fixes merged-emitter textures being dropped on save, which crashed. Also Lily's EmitterData.json docs, mRama's video tutorial pinned 3/2026, TNN's eff_lib (ultimate-research/eff_lib), the In-game Effect Viewer (gamebanana.com/tools/14192), and One Slot Effects (gamebanana.com/mods/549058).

## 5. Supporting more than one game version

- **TNN recommends byte-pattern offset searching;** his stage_config survived every 13.0.x update. Two pitfalls. Keep ADRP/LDR pairs out of signatures, because they differ between versions. Do not sig-scan common bytecode such as a bare `ret` base virtual; find where the vtable is installed into the class and decode the slot instead (TNN, #modding-discussion 9/2026). **E.** Most authors hard-code offsets: CSK has about 120, and updating takes minutes to days (GoldMario777, Coolsonickirby, PhazoGanon 9/2026).
- **One user-facing approach:** a moveset that supports both versions asks the user to create a `1305.marker` file, and the plugin then picks its 13.0.5 offsets (Conker hotfix, #mod-help 9/2026). Tyrant Rave ships one build for 13.0.4 and 13.0.5 (gamebanana.com/mods/494444). Auto-detecting the version is better than asking the user (inferred). MOSAIC picks plugin versions from the installed game version (FIREXDF 10/2026). **U.**
- **Labelled 13.0.5 main:** WuBoy's public Ghidra server (ghidra.wuserv.dev, port 13100, Ghidra 12.0) holds every fighter NRO, common, item, and main; his 13.0.5 main labels every fighter and weapon vtable (pinned 1/2026; 10/2026). Ghidra's Weapon struct is incomplete, so trust the assembly (0x90, not 0x28; WuBoy 10/2026). **E.** Atamol/ssbu-atamol-research and ssbu-call-sniffer add static and runtime cross-references (10/2026).

## 6. Packaging for players

- **Plugin folder:** atmosphere/contents/01006A800016E000/romfs/skyline/plugins. Mod folders go in ultimate/mods/<name>.
- **Standard dependency list, posted repeatedly (10/2026):** Skyline (skyline-dev/skyline), ARCropolis (Raytwo/ARCropolis), NRO Hook (ultimate-research/nro-hook-plugin), Smashline 2 (HDR-Development/smashline), Param Config (CSharpM7/lib_paramconfig), One Slot Effects (gamebanana.com/mods/549058), and The CSK Collection (gamebanana.com/mods/499008; the 13.0.5 build is pinned in #modsharing).
- **Don't bundle dependency binaries.** Bundled copies go stale and are a top crash cause. smashline_hook and acmd_hook cannot coexist with smashline_plugin (TNN's FAQ post). **E.**
- **ARCropolis is "no longer just a plugin"** since 4.1.x. Players must copy the release's ultimate folder too, or they get error 2-0069 for missing sd:/ultimate/arcropolis/resources files (CorbataLM, today; TNN 9/2026). **E.**
- **Common mistakes:** the archive bit, fixed with Hekate > Tools > Arch Bit; a corrupt sd:/ultimate/arcropolis/config, fixed by deleting it; plugins from the wrong version; and VS-screen crashes on added slots because the mod ships only its changed files. **E.**
- **Added-slot config rules,** from the FAQ thread "Why is my added slot crashing at the VS screen?" (CorbataLM 7/2026):
  - Copy every base-slot file (camera, motion, every article model, SFX, and voice) into the lowest added slot, then generate the config.
  - share-to-vanilla holds only tonelabels and Kirby-hat files.
  - share-to-added holds files shared across two or more added slots, sourced from the lowest added slot.
  - new-dir-files lists every new file.
  - The UltPlaylists bot's `u!optimize` command automates this. **E.**
- **Marker files** are the reslotting convention. The plugin checks for a 0-byte marker in model/body/cXX or motion/body/cXX, so players can move the moveset with Reslotter; without markers the slots are hard-coded (CorbataLM, nolan 8/2026). A stray marker folder creates a 9th alt (Reye 9/2026). **E.**
- **CSS slots:** CSK's CSS Manager, or MOSAIC's CSS editor (MOSAIC replaced FightPlanner and handles GameBanana 1-click installs). There is a consumer guide at smash-academy.vercel.app/courses/master-consumer/css-manager. Movesets conventionally use c120–c127 and up.

## 7. Tools and plugins for 13.0.5 (status today)

- **Smashline 2:** v1.6.8 is current. It fixes a crash from the call_coroutine_hook offset and adds StaticFighterData caching (linked 10/2026). v1.6.6 is the 13.0.4 build. `.set_costume(vec)` has done per-slot acmd, status, and opff installs since v1.6.0 (4/2025). mRama's migration notes (4/2025), all **E**:
  - Drop `is_<char>` checks and `original_status` calls.
  - Keep kind checks in vtable hooks.
  - Build the slot list from CSK's MARKED_COLORS.
  - Call install at the end of `mods_mounted`.
  - Common statuses cannot be costume-slotted (3/2026).
  - Always build with `--release` (WuBoy 9/2026).
- **ARCropolis:** v4.0.9 added 13.0.5 support (by WuBoytH). v4.0.10 and v4.1.0 brought much faster boot and native menus, and v4.1.1 (about 9/28) is current.
- **The CSK Collection:** Coolsonickirby pinned an untested 13.0.5 build in #modsharing (9/14/2026); there is no official release. Its stage redirection can crash at boot with an access violation in the stage table; it is opt-in through enable_stage_redirection.flag (TNN, CorbataLM 10/2026). **E.**
- **lib_paramconfig:** per-slot params through `update_int_2` / `update_float_2` / `update_attribute_mul_2(kind, slots, (param, sub, value))`. Weapons take a negative kind. It needs no update for 13.0.5. Fighter scale cannot be slotted with it, and one version crashed Pokémon Trainer (7/2026). One report says it did nothing on moveset slots while working on vanilla ones (5/2026). **E/U.**
- **Unchanged for 13.0.5:** NRO Hook, Share Files, Param Config, and Stage Config. **Updated:** One Slot Effects, CSS Controls (gamebanana.com/mods/714100), Training Modpack, and Stage Alts (WuBoytH/stage-alts-2) (Nin10Doug's list, 9/2026).
- **Dumps:** the Coolsonickirby/SSBU-Dumped-Status-Scripts dump now matches Ghidra output, including FUN_ functions (Lily, PR #3, 10/2026); Ghidra is still needed for common, item, and main. WuBoytH/SSBU-Dumped-Scripts and SSBU-Dumped-Motion-Lists cover ACMD and motion lists.
- **motion_list:** yamlist (`yamlist asm motion_list.yml -o motion_list.bin -l Labels.txt`). ARCropolis also reads .yml directly, but .bin parses faster (TNN 1/2025).
- **In development: a "clone engine"** (associated with "Sinto"; not confirmed public). It reportedly adds new fighter_kinds, item, stage, and CPU slotting, and duplicates vtables (VernonViper, GoldMario777, 9–10/2026). Separately, C/IdleClimber loads extra fighter NROs without using a player slot (8/2026). **U.**

## 8. Crash causes on 13.0.5

- **Smashline panic** "NotRelocated, src/create_agent.rs:1181" on match load. It appeared with the latest plugins on 13.0.4, which is a version mismatch, and on 13.0.5 before the 1.6.8 fix; one case on Eden is unresolved (9/2026). **U.**
- **Added slots:**
  - Missing model files, tonelabels, or banks cause crashes at the VS or results screen.
  - Slots over c07 crash on most characters without CSK or One Slot Effects (today, unanswered).
  - CSS Preserve does not handle added slots (9/2026).
- **Cloned weapons:** see §3. A Terry host also crashed on match load with a cloned article (11/2025, unanswered).
- **Effects:** a smashline crash while loading fighter effects means the moveset lacks an effects file or is outdated (GoldMario777 10/2024). One Slot Effects needs nro_hook.
- **Movesets in general:** "Hook"-based movesets crash until their offsets are updated (Devory, Nano 9–10/2026). Side by side on 13.0.5, ~50 movesets passed. Senator Armstrong's up-B crashes on hit, and Zeraora hides other fighters' projectiles (Alexfrito, #ult-modding-community, today). **U.**

---

## Most useful for the builder

1. Use `clone_weapon(..., false)` with the `static mut ID = vanilla_count; ID += clone_weapon(...)` pattern. Mark every clone unpocketable, and refuse DLC donors, Kirby hosts, and hosts with 10+ articles.
2. Install every agent with `.set_costume(slots)` from CSK's marked slots, and ship marker files so players can reslot.
3. Command inputs: set the CAN_SPECIAL_COMMAND flag plus `global_table[0x3C].assign(...)`, but detect hosts that already own a checker (Terry, Ryu, Ken, Kazuya).
4. Sounds: no community tool adds new tones, so our bank-growth tool is unique. Never put .nus3bank in config.json, and always ship .tonelabel files.
5. Effects: prefer merging emitters into the host .eff with the joobert EffectConverter v1.10 over transplanting; transplants are unreliable across alts.
6. Version support: offset-search instead of hard-coding; for labelled 13.0.5 vtables, use WuBoy's Ghidra server.
7. Item donors must be present in the match (load them as a hidden NRO or a CPU), or the builder should use the host's own items.
8. Watch the "clone engine"; it may make new-kind characters practical.
