//! Carried-slot presets ported from our previous trainer.
use crate::trainer::{WeaponAttachmentEntry, WeaponCatalogEntry};
pub const LABELS: [&str; 5] = [
    "Sniper + rifle + two handguns",
    "Rifle + shotgun + two handguns",
    "Shotgun + launcher + two handguns",
    "Random firearm mix",
    "Silenced sniper + silenced pistol",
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
}
#[derive(Clone, Debug)]
pub struct Plan {
    pub items: Vec<Item>,
    pub clear: Vec<u32>,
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
                || n.contains("kalinga")
            {
                SNIPER
            } else {
                RIFLE
            }
        }
        "Heavy & Throwables" => {
            if n.contains("grenade") || n.contains("molotov") || n.contains("throwing") {
                THROW
            } else if n.contains("launcher") || n.contains("rpg") {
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
    let w = candidates[next(seed) % candidates.len()];
    items.push(Item {
        hash: w.hash32,
        ammo: if g == LAUNCHER { 10 } else { 200 },
        suppressor: if silent {
            suppressor_for(w, attachments)
        } else {
            None
        },
    });
    true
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
    let mut items = Vec::new();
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
                ammo: 25,
                suppressor: None,
            });
        }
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
        ]
    }
    #[test]
    fn presets_obey_carry_slots_and_keep_tools_out() {
        for p in 0..5 {
            let plan = build(&catalog(), p, 3).unwrap();
            assert_eq!(plan.items.len(), 6);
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
}
