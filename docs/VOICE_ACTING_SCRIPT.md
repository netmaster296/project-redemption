# Project Redemption — Original NPC Voice Acting Script & Drop-In Replacement Table

All original NPC dialogue lines below can be replaced at any time by dropping a **48 kHz mono 16-bit PCM `.wav`**
(plus optional `.lip`) with the matching 16-character Odyssey ResRef into `pack/override/` — zero engine rebuild required.

Canonical KOTOR II companions and story characters always retain their authentic read-only retail voice files.

| ResRef (`<= 16` chars) | Character | Voice / DSP | Subtitle Text |
| :--- | :--- | :--- | :--- |
| `pr_hn_intro` | Nara Solis (HoloNet Anchor) | `tara` / `holonet_anchor` | HoloNet Galactic Wire online. Select a channel for live Republic bulletins, Outer Rim commerce, or Underground Circuit standings. |
| `pr_hn_peragus` | Nara Solis (HoloNet Anchor) | `tara` / `holonet_anchor` | Galactic Dispatch: Following the catastrophic loss of the Peragus fuel facility, Telos Citadel Station faces acute energy rationing while Senate oversight committees demand answers. |
| `pr_hn_bazaar` | Nara Solis (HoloNet Anchor) | `tara` / `holonet_anchor` | Outer Rim Commerce: The Refugee Landing Ring on Nar Shaddaa has erupted into a sprawling open-air bazaar. Visitors are advised to watch their credit pouches near the upper market arches. |
| `pr_hn_ufc_open` | Nara Solis (HoloNet Anchor) | `tara` / `holonet_anchor` | Galactic Unarmed Circuit: Qualifiers are open on Telos, Dantooine, and Onderon. Only hand-to-hand contenders may challenge reigning champion Vorgath the Breaker on Nar Shaddaa. |
| `pr_hn_ufc_win` | Nara Solis (HoloNet Anchor) | `tara` / `holonet_anchor` | Breaking Sports Flash: Vorgath the Breaker has fallen! An unknown challenger just claimed the Nar Shaddaa Unarmed Championship in front of a stunned ring crowd! |
| `pr_hn_rumors` | Nara Solis (HoloNet Anchor) | `tara` / `holonet_anchor` | Deep Space Wire: Freighter crews report coordinated raids along Outer Rim hyperspace lanes, while whispered rumors speak of hidden guild agents operating beneath Nar Shaddaa's black market. |
| `pr_bz_vex_hi` | Vexxa (Bazaar Tech Peddler) | `leah` / `bazaar_merchant` | Fresh off the landing pad? Step under the awning, spacer. Best salvage, combat implants, and upgraded wraps on the entire Smuggler's Moon. |
| `pr_bz_vex_lore` | Vexxa (Bazaar Tech Peddler) | `leah` / `bazaar_merchant` | Half the ring turned into a bazaar overnight once the Exchange loosened docking tariffs. Just keep your hand on your belt—there's a fast-fingered kid working the north arch. |
| `pr_bz_dar_hi` | Daro (Spice & Curios Dealer) | `dan` / `bazaar_merchant` | Stims, adrenal shots, rare parts—no Imperial customs, no Republic manifests. Name your price or keep walking. |
| `pr_bz_dar_lore` | Daro (Spice & Curios Dealer) | `dan` / `bazaar_merchant` | You think this bazaar's wild? Wait till you find the real black market down below. Men wear borrowed faces down there—best not ask who's paying their contracts. |
| `pr_bz_kor_hi` | Korr (Wandering Bazaar Hawker) | `zac` / `bazaar_merchant` | Step right up! Finest Outer Rim wares on the promenade! And if you've got iron fists, Braxo's taking challengers over at the east ring! |
| `pr_bz_kor_tip` | Korr (Wandering Bazaar Hawker) | `zac` / `bazaar_merchant` | Watch your pockets near that arch, friend! Little Pikk lifted fifty credits off a Rodian merc five minutes ago and vanished into the crowd. |
| `pr_pk_caught` | Pikk (Street Pickpocket) | `zac` / `street_kid` | Hey—! Let go of my wrist! I didn't touch your credits, I swear—I tripped into you! |
| `pr_pk_plea` | Pikk (Street Pickpocket) | `zac` / `street_kid` | Alright, alright, here's your pouch! You don't understand—if I don't bring fifty credits back to the Exchange runners by nightfall, they break my ribs! |
| `pr_pk_ls` | Pikk (Street Pickpocket) | `zac` / `street_kid` | Wait... you really mean it? Nobody on Nar Shaddaa ever gave me a straight shot before. I'll head to the Refugee Sector and leave the gang behind. Thank you. |
| `pr_pk_ds` | Pikk (Street Pickpocket) | `zac` / `street_kid` | Can't... breathe! Please... let go! |
| `pr_pk_undiv` | Pikk (Street Pickpocket) | `zac` / `street_kid` | Here are every last one of your credits. I'm done running in the dark... I'll gather the other kids and turn ourselves in to the port wardens. |
| `pr_ufc_tel_hi` | Iron-Knuckle Torv (Telos Qualifier) | `dan` / `pit_fighter` | Looking for the Galactic Unarmed Circuit? You're staring at Citadel Station's gatekeeper. Drop the blades, wrap your knuckles, and show me if you belong on Nar Shaddaa. |
| `pr_ufc_tel_win` | Iron-Knuckle Torv (Telos Qualifier) | `dan` / `pit_fighter` | Ugh... heavy hands, spacer. You earned the Telos Qualifier mark and the purse. Try Dantooine or Onderon next—or head straight for Braxo's pit on Nar Shaddaa. |
| `pr_ufc_dan_hi` | Sera Vane (Dantooine Qualifier) | `jess` / `pit_fighter` | No blasters, no sabers, no excuses. Echani combat reads a warrior's true spirit through bare hands alone. Step into the circle when you're ready. |
| `pr_ufc_dan_win` | Sera Vane (Dantooine Qualifier) | `jess` / `pit_fighter` | Clean footwork, relentless timing. You've earned the Dantooine Qualifier seal. Vorgath fights like a battering ram—use that speed against him on Nar Shaddaa. |
| `pr_ufc_ond_hi` | Krag the Tusken-Breaker (Onderon Qualifier) | `leo` / `pit_fighter` | Hah! Another contender thinks they can survive Onderon's bare-knuckle qualifier? Put your weapons away—I broke three Mandalorian shockboxers before breakfast! |
| `pr_ufc_ond_win` | Krag the Tusken-Breaker (Onderon Qualifier) | `leo` / `pit_fighter` | Alright, alright—you hit like a speeder bike! Take the Onderon purse and the qualifier token. Go put Vorgath flat on the Nar Shaddaa deck for me! |
| `pr_ufc_brx_hi` | Braxo (Nar Shaddaa Pit Promoter) | `dan` / `ring_announcer` | Welcome to the Nar Shaddaa Underground Ring—the headline stage of the Galactic Unarmed Circuit! No blades, no blasters, just bone and grit. Here to watch, or here to challenge Vorgath? |
| `pr_ufc_brx_go` | Braxo (Nar Shaddaa Pit Promoter) | `dan` / `ring_announcer` | Ladies, gentlemen, and smugglers of Nar Shaddaa—CLEAR THE DECK! Our headline championship bout starts NOW! Weapons stowed—FIGHT! |
| `pr_ufc_brx_win` | Braxo (Nar Shaddaa Pit Promoter) | `dan` / `ring_announcer` | Unbelievable! Vorgath the Breaker is down! Raise your hands, champion—the Nar Shaddaa Championship Purse and the Undisputed Belt are yours! |
| `pr_ufc_vrg_hi` | Vorgath the Breaker (Galactic Champion) | `dan` / `pit_fighter` | So you fought your way across the galaxy to stand in my ring. Good. I was getting tired of breaking amateurs. Raise your fists. |
| `pr_ufc_vrg_win` | Vorgath the Breaker (Galactic Champion) | `dan` / `pit_fighter` | Ha... a true warrior's strike. Take the belt and my championship gauntlets, exile. The Nar Shaddaa ring has a worthy champion. |
