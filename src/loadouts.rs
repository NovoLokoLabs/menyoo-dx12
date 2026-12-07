//! Carried-slot presets ported from our previous trainer.
use crate::trainer::{WeaponAttachmentEntry, WeaponCatalogEntry};
pub const LABELS: [&str; 12] = [
    "Sniper + rifle + two handguns",
    "Rifle + shotgun + two handguns",
    "Shotgun + launcher + two handguns",
    "Random firearm mix",
    "Silenced sniper + silenced pistol",
    "Close quarters: SMG + shotgun",
    "Support: rifle + machine gun",
    "Scout: sniper + SMG",
    "Sidearms + field equipment",
    "Field equipment only (keep weapons)",
    "Anti-armour: H-AT + rifle",
    "Unique weapons: sniper + SMG",
];
pub const PISTOL: u32 = 0x18D5FA97;
pub const SMG: u32 = 0xC6E9A5C5;
pub const RIFLE: u32 = 0x39D5C192;
pub const SHOTGUN: u32 = 0x33431399;
pub const SNIPER: u32 = 0xB7BBD827;
pub const LMG: u32 = 0x451B04BC;
pub const LAUNCHER: u32 = 0xA27A4F9F;
pub const THROW: u32 = 0x5C4C5883;
pub const MELEE: u32 = 0xD49321D4;
#[derive(Clone, Debug)]
pub struct Item {
    pub hash: u32,
    pub ammo: u32,
    pub suppressor: Option<u32>,
    pub alternatives: Vec<u32>,
}
#[derive(Clone, Debug)]
pub struct Plan {
    pub items: Vec<Item>,
    pub clear: Vec<u32>,
}
pub fn retry_item(plan: &mut Plan, index: usize) -> Option<u32> {
    let used: Vec<_> = plan.items.iter().enumerate().filter(|(i,_)| *i!=index).map(|(_,i)| i.hash).collect();
    let item=plan.items.get_mut(index)?;
    while !item.alternatives.is_empty() {
        let hash=item.alternatives.remove(0);
        if !used.contains(&hash) { item.hash=hash; return Some(hash); }
    }
    None
}
/// Tools use their discovered item definitions, never a guessed weapon hash.
pub fn field_tool(w: &WeaponCatalogEntry) -> bool {
    let name = format!("{} {}", w.name, w.model_name).to_ascii_lowercase();
    ["binocular", "flashlight", "torch", "fishing rod", "fishingrod", "fishing_rod"]
        .iter().any(|part| name.contains(part))
}
pub fn knife(w: &WeaponCatalogEntry) -> bool {
    let n = w.name.to_lowercase();
    ["knife", "dagger", "switchblade"]
        .iter()
        .any(|x| n.contains(x))
}
fn compact(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}
/// Select an actual discovered suppressor component, never a muzzle brake/choke.
pub fn suppressor_for(
    w: &WeaponCatalogEntry,
    attachments: &[WeaponAttachmentEntry],
) -> Option<u32> {
    let weapon = compact(&w.name);
    let model = compact(&w.model_name);
    attachments
        .iter()
        .filter(|a| a.is_physical_comp && a.item_hash32 != 0)
        .find(|a| {
            let name = a.name.to_lowercase();
            if !name.contains("suppressor") && !name.contains("silencer") {
                return false;
            }
            let normalized = compact(&name);
            (!weapon.is_empty() && normalized.contains(&weapon))
                || (!model.is_empty() && normalized.contains(&model))
                || (group(w) == PISTOL && (name.contains("pistol") || name.contains("handgun")))
                || (group(w) == SNIPER && name.contains("sniper"))
        })
        .map(|a| a.item_hash32)
        .or_else(|| {
            // This build exposes one real component simply named "Suppressor".
            // Permit an unambiguous generic component; the mount result is still verified in-game.
            let mut generic = attachments.iter().filter(|a| {
                a.is_physical_comp && a.item_hash32 != 0
                    && matches!(compact(&a.name).as_str(), "suppressor" | "silencer")
            });
            let first = generic.next()?;
            generic.next().is_none().then_some(first.item_hash32)
        })
}
pub fn group(w: &WeaponCatalogEntry) -> u32 {
    if field_tool(w) { return 0; }
    if [
        PISTOL, SMG, RIFLE, SHOTGUN, SNIPER, LMG, LAUNCHER, THROW, MELEE,
    ]
    .contains(&w.weapon_group)
    {
        return w.weapon_group;
    }
    let n = w.name.to_lowercase();
    match w.category.as_str() {
        "Melee" => MELEE,
        "Pistols & Sidearms" => PISTOL,
        "SMGs" => SMG,
        "Shotguns" => SHOTGUN,
        "Rifles & Snipers" => {
            if n.contains("sniper")
                || n.contains("laird")
                || n.contains("ff-sr")
                || n.contains("sm-69")
                || n.contains("sms-01")
            {
                SNIPER
            } else {
                RIFLE
            }
        }
        "Heavy & Throwables" => {
            if n.contains("grenade") || n.contains("molotov") || n.contains("throwing") {
                THROW
            } else if n.contains("launcher") || n.contains("rpg") || n.contains("h-at") {
                LAUNCHER
            } else {
                0
            }
        }
        _ => 0,
    }
}
fn next(seed: &mut u64) -> usize {
    *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
    (*seed >> 32) as usize
}
fn pick(
    weapons: &[WeaponCatalogEntry],
    items: &mut Vec<Item>,
    g: u32,
    silent: bool,
    attachments: &[WeaponAttachmentEntry],
    seed: &mut u64,
) -> bool {
    let candidates: Vec<_> = weapons
        .iter()
        .filter(|w| {
            w.hash32 != 0
                && group(w) == g
                && (!silent || suppressor_for(w, attachments).is_some())
                && !items.iter().any(|i| i.hash == w.hash32)
        })
        .collect();
    if candidates.is_empty() {
        return false;
    }
    // Prefer concrete named variants, keeping the exact definition hash for the native grant.
    // Suppressed loadouts deliberately prefer the requested compatible base models.
    let preferred: &[&str] = match (g,silent) {
        (PISTOL,true)=>&["Duke 1922"],
        (SNIPER,true)=>&["Shrewsbury SM-69", "Shrewsbury SMS-01"],
        (LAUNCHER,_)=>&["Hauners H-AT"],
        (PISTOL,_)=>&["Convict Kalinga .50", "Couch Potato Mustang .357"],
        (SMG,_)=>&["Chromium W-10", "Crabshack VF5", "Conspiracist Type 9"],
        (RIFLE,_)=>&["Clunker 556", "Cockroach Xtreme 556", "Cold War 556"],
        (SNIPER,_)=>&["Cruel Huntsman's SM-69", "FIB SM-69", "Firebreak SM-69"],
        (SHOTGUN,_)=>&["CPD Moreland 850", "Darknite Drifter"],
        _=>&[],
    };
    let w = preferred.iter().find_map(|name|candidates.iter().find(|w|w.name.eq_ignore_ascii_case(name)).copied())
        .unwrap_or_else(||candidates[next(seed) % candidates.len()]);
    items.push(Item {
        hash: w.hash32,
        alternatives: Vec::new(),
        ammo: if g == LAUNCHER { 10 } else { 200 },
        suppressor: if silent {
            suppressor_for(w, attachments)
        } else {
            None
        },
    });
    true
}
fn required_field_equipment(weapons:&[WeaponCatalogEntry])->Result<Vec<Item>,String> {
    let mut result=Vec::new();
    for (label,terms) in [
        ("binoculars", &["binocular"][..]),
        ("torch", &["torch","flashlight"][..]),
        ("fishing rod", &["fishing rod","fishingrod","fishing_rod"][..]),
    ] {
        let Some(w)=weapons.iter().find(|w|w.hash32!=0 && terms.iter().any(|t|format!("{} {}",w.name,w.model_name).to_ascii_lowercase().contains(t))) else {
            return Err(format!("Missing {label} definition; existing weapons kept. Rescan catalogue."));
        };
        result.push(Item {hash:w.hash32,ammo:0,suppressor:None,alternatives:Vec::new()});
    }
    Ok(result)
}
pub fn build_with_attachments(
    weapons: &[WeaponCatalogEntry],
    preset: u8,
    mut seed: u64,
    attachments: &[WeaponAttachmentEntry],
) -> Result<Plan, String> {
    if preset as usize >= LABELS.len() {
        return Err("Unknown loadout.".into());
    }
    // Validate all mandatory equipment before clearing or replacing any carried weapons.
    let equipment=required_field_equipment(weapons)?;
    let mut items = Vec::new();
    if preset == 9 {return Ok(Plan {items:equipment,clear:Vec::new()});}
    let silent = preset == 4;
    if !pick(weapons, &mut items, PISTOL, silent, attachments, &mut seed) {
        return Err(if silent {
            "No discovered suppressor matches a pistol. Existing weapons kept."
        } else {
            "No handgun is available."
        }
        .into());
    }
    if !pick(weapons, &mut items, PISTOL, false, attachments, &mut seed) {
        return Err("Two different handguns are required.".into());
    }
    let groups = match preset {
        0 | 4 => [SNIPER, RIFLE],
        1 => [RIFLE, SHOTGUN],
        2 => [SHOTGUN, LAUNCHER],
        5 => [SMG, SHOTGUN],
        6 => [RIFLE, LMG],
        7 => [SNIPER, SMG],
        8 => [0, 0],
        10 => [LAUNCHER, RIFLE],
        11 => [SNIPER, SMG],
        _ => {
            let all = [SMG, RIFLE, SHOTGUN, SNIPER, LMG, LAUNCHER];
            let mut available: Vec<_> = all
                .into_iter()
                .filter(|&g| weapons.iter().any(|w| group(w) == g))
                .collect();
            if available.len() < 2 {
                return Err("Two long-gun classes are required.".into());
            }
            let a = available.remove(next(&mut seed) % available.len());
            [a, available[next(&mut seed) % available.len()]]
        }
    };
    for g in groups {
        if g == 0 { continue; }
        if !pick(
            weapons,
            &mut items,
            g,
            silent && g == SNIPER,
            attachments,
            &mut seed,
        ) {
            return Err(if silent && g == SNIPER {
                "No discovered suppressor matches a sniper. Existing weapons kept."
            } else {
                "A required long-gun class is unavailable."
            }
            .into());
        }
    }
    let knives: Vec<_> = weapons
        .iter()
        .filter(|w| group(w) == MELEE && knife(w) && w.hash32 != 0)
        .collect();
    if let Some(w) = knives.get(next(&mut seed) % knives.len().max(1)) {
        items.push(Item {
            hash: w.hash32,
            alternatives: Vec::new(),
            ammo: 0,
            suppressor: None,
        });
    }
    for w in weapons
        .iter()
        .filter(|w| group(w) == THROW && w.hash32 != 0)
    {
        if !items.iter().any(|i| i.hash == w.hash32) {
            items.push(Item {
                hash: w.hash32,
                alternatives: Vec::new(),
                ammo: 25,
                suppressor: None,
            });
        }
    }
    items.extend(equipment);
    let selected: Vec<_> = items.iter().map(|i| i.hash).collect();
    for item in &mut items {
        if item.suppressor.is_some() { continue; }
        let Some(original) = weapons.iter().find(|w| w.hash32 == item.hash) else { continue };
        let class = group(original);
        if ![PISTOL,SMG,RIFLE,SHOTGUN,SNIPER,LMG,LAUNCHER].contains(&class) { continue; }
        item.alternatives = weapons.iter().filter(|w| w.hash32 != 0 && group(w)==class && !selected.contains(&w.hash32))
            .map(|w| w.hash32).take(8).collect();
    }
    let clear = weapons
        .iter()
        .filter(|w| {
            let g = group(w);
            g != 0 && g != THROW && !(g == MELEE && knife(w))
        })
        .map(|w| w.hash32)
        .filter(|&h| h != 0)
        .collect();
    Ok(Plan { items, clear })
}
pub fn give_request(hash: u32, inventory: u32, ammo: u32) -> crate::trainer::WeaponAddDesc {
    let mut desc = crate::trainer::WeaponAddDesc::default();
    for (offset, value) in [
        (0x28, 1),
        (0x2c, 1),
        (0x64, hash),
        (0x6c, inventory),
        (0x70, 0xBC93F7C8),
        (0x74, ammo),
        (0x78, 0xA1212100),
        (0x7c, 2),
    ] {
        desc.raw[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    desc
}
#[cfg(test)]
fn build(w: &[WeaponCatalogEntry], p: u8, seed: u64) -> Result<Plan, String> {
    build_with_attachments(
        w,
        p,
        seed,
        &[
            WeaponAttachmentEntry {
                name: "Pistol Suppressor".into(),
                slot_kind: "Suppressor / Muzzle".into(),
                item_hash32: 100,
                cat_hash32: 100,
                is_physical_comp: true,
            },
            WeaponAttachmentEntry {
                name: "Silenced Sniper Suppressor".into(),
                slot_kind: "Suppressor / Muzzle".into(),
                item_hash32: 101,
                cat_hash32: 101,
                is_physical_comp: true,
            },
        ],
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    fn weapon(h: u32, g: u32, n: &str) -> WeaponCatalogEntry {
        WeaponCatalogEntry {
            name: n.into(),
            model_name: String::new(),
            category: String::new(),
            has_display_name: true,
            hash32: h,
            weapon_group: g,
            award_hash32: 0,
            ammo_hash32: 0,
            ammo_award_hash32: 0,
            ammo_types: 0,
            is_firearm: true,
            in_inv_db: true,
            free_award: true,
            cat_direct_ok: true,
            has_degradation: false,
        }
    }
    fn catalog() -> Vec<WeaponCatalogEntry> {
        vec![
            weapon(1, PISTOL, "Silenced Pistol"),
            weapon(2, PISTOL, "Pistol"),
            weapon(3, SNIPER, "Silenced Sniper"),
            weapon(4, RIFLE, "Rifle"),
            weapon(5, SHOTGUN, "Shotgun"),
            weapon(6, LAUNCHER, "Launcher"),
            weapon(7, MELEE, "Knife"),
            weapon(8, THROW, "Grenade"),
            weapon(9, MELEE, "Bat"),
            weapon(20, MELEE, "Binoculars"),
            weapon(21, MELEE, "Torch"),
            weapon(22, MELEE, "Fishing Rod"),
        ]
    }
    #[test]
    fn presets_obey_carry_slots_and_keep_tools_out() {
        for p in 0..5 {
            let plan = build(&catalog(), p, 3).unwrap();
            assert_eq!(plan.items.len(), 9);
            assert_eq!(plan.items.iter().filter(|i| i.hash <= 2).count(), 2);
            assert!(!plan.items.iter().any(|i| i.hash == 9));
            assert!(!plan.clear.contains(&7));
            assert!(!plan.clear.contains(&8));
            assert!(plan.clear.contains(&9));
            assert_eq!(plan.items.iter().find(|i| i.hash == 7).unwrap().ammo, 0);
        }
    }
    #[test]
    fn silenced_preset_uses_regular_guns_and_real_suppressors() {
        let mut c = catalog();
        c[0].name = "Regular Pistol".into();
        c[2].name = "Regular Sniper".into();
        let plan = build(&c, 4, 2).unwrap();
        assert_eq!(
            plan.items.iter().filter(|i| i.suppressor.is_some()).count(),
            2
        );
        assert!(build_with_attachments(&c, 4, 2, &[]).is_err());
        let brake = WeaponAttachmentEntry {
            name: "Pistol Muzzle Brake".into(),
            slot_kind: "Suppressor / Muzzle".into(),
            item_hash32: 111,
            cat_hash32: 111,
            is_physical_comp: true,
        };
        assert!(suppressor_for(&c[0], &[brake]).is_none());
    }
    #[test]
    fn generic_suppressor_is_usable_only_when_unambiguous() {
        let part = WeaponAttachmentEntry { name: "Suppressor".into(), slot_kind: "Suppressor / Muzzle".into(), item_hash32: 0x00C691A4, cat_hash32: 0, is_physical_comp: true };
        let plan = build_with_attachments(&catalog(), 4, 2, &[part.clone()]).unwrap();
        assert_eq!(plan.items.iter().filter(|i| i.suppressor == Some(part.item_hash32)).count(), 2);
        let mut other = part.clone(); other.item_hash32 += 1;
        assert!(build_with_attachments(&catalog(), 4, 2, &[part, other]).is_err());
    }
    #[test]
    fn grant_request_matches_previous_trainer_without_carry_bypass() {
        let d = give_request(0x12345678, 42, 200);
        let at = |o| u32::from_le_bytes(d.raw[o..o + 4].try_into().unwrap());
        assert_eq!(at(0x28), 1);
        assert_eq!(at(0x2c), 1);
        assert_eq!(at(0x64), 0x12345678);
        assert_eq!(at(0x6c), 42);
        assert_eq!(at(0x70), 0xBC93F7C8);
        assert_eq!(at(0x74), 200);
        assert_eq!(at(0x78), 0xA1212100);
        assert_eq!(at(0x7c), 2);
        assert_eq!(d.raw[0x81], 0);
        assert!(d.raw[..0x28].iter().all(|&b| b == 0));
    }
    #[test]
    fn incomplete_plan_does_not_clear_existing_weapons() {
        assert!(build(&[weapon(1, PISTOL, "Pistol")], 0, 3).is_err());
    }
    #[test]
    fn equipment_plan_keeps_firearms_and_deduplicates_tools() {
        let mut c = catalog();
        c.extend([weapon(20, RIFLE, "Binoculars"), weapon(21, MELEE, "Torch"),
            weapon(22, RIFLE, "Fishing Rod"), weapon(20, RIFLE, "Binoculars")]);
        let plan = build(&c, 9, 1).unwrap();
        assert_eq!(plan.items.iter().map(|i| i.hash).collect::<Vec<_>>(), vec![20,21,22]);
        assert!(plan.clear.is_empty());
        assert!(plan.items.iter().all(|i| i.ammo == 0));
        let combat = build(&c, 0, 1).unwrap();
        assert!(!combat.clear.iter().any(|h| [20,21,22].contains(h)));
        assert_eq!(combat.items.iter().filter(|i| [20,21,22].contains(&i.hash)).count(),3);
        assert!(build(&catalog().into_iter().filter(|w|!field_tool(w)).collect::<Vec<_>>(),9,1).is_err());
    }
    #[test]
    fn expanded_presets_obey_long_gun_limits() {
        let mut c = catalog();
        c.extend([weapon(30,SMG,"SMG"),weapon(31,LMG,"Machine Gun")]);
        for preset in 5..=8 {
            let plan=build(&c,preset,1).unwrap();
            assert_eq!(plan.items.iter().filter(|i| c.iter().any(|w| w.hash32==i.hash && group(w)==PISTOL)).count(),2);
            let longs=plan.items.iter().filter(|i| c.iter().any(|w| w.hash32==i.hash && [SMG,RIFLE,SHOTGUN,SNIPER,LMG,LAUNCHER].contains(&group(w)))).count();
            assert_eq!(longs,if preset==8 {0}else{2});
        }
    }
    #[test]
    fn requested_weapons_are_preferred_and_equipment_is_mandatory() {
        let mut c=catalog();
        c.extend([weapon(30,PISTOL,"Duke 1922"),weapon(31,SNIPER,"Shrewsbury SM-69"),
            weapon(32,LAUNCHER,"Hauners H-AT"),weapon(33,RIFLE,"Clunker 556"),weapon(34,SMG,"Chromium W-10")]);
        let suppressed=build(&c,4,7).unwrap();
        for hash in [30,31] {assert!(suppressed.items.iter().any(|i|i.hash==hash && i.suppressor.is_some()));}
        let anti_armour=build(&c,10,7).unwrap();
        for hash in [32,33,20,21,22] {assert!(anti_armour.items.iter().any(|i|i.hash==hash));}
        let missing=c.into_iter().filter(|w|w.hash32!=22).collect::<Vec<_>>();
        assert!(build(&missing,10,7).unwrap_err().contains("fishing rod"));
    }
    #[test]
    fn refused_weapon_retries_are_bounded_distinct_and_same_class() {
        let mut c=catalog();c.extend([weapon(40,PISTOL,"Third pistol"),weapon(41,PISTOL,"Fourth pistol")]);
        let mut plan=build(&c,0,1).unwrap();
        let index=plan.items.iter().position(|i| c.iter().any(|w| w.hash32==i.hash && group(w)==PISTOL)).unwrap();
        let alternatives=plan.items[index].alternatives.len();
        assert!(alternatives>0);
        for _ in 0..alternatives {
            if let Some(hash)=retry_item(&mut plan,index) {
                assert_eq!(group(c.iter().find(|w|w.hash32==hash).unwrap()),PISTOL);
                assert_eq!(plan.items.iter().filter(|i|i.hash==hash).count(),1);
            }
        }
        assert_eq!(retry_item(&mut plan,index),None);
        assert_eq!(retry_item(&mut plan,usize::MAX),None);
    }
}
