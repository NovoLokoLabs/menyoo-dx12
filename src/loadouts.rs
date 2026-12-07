//! Explicit carried-weapon loadouts. Definition IDs and inventory identities stay separate.
use crate::trainer::{WeaponAttachmentEntry, WeaponCatalogEntry};
pub const LABELS: [&str;12]=[
    "All-rounder: rifle + shotgun",
    "Marksman: sniper + rifle",
    "Breacher: shotgun + SMG",
    "Heavy assault: H-AT + rifle",
    "Suppressed: Duke 1922 + SM-69",
    "Street uniques: SMG + shotgun",
    "Support: rifle + machine gun",
    "Scout: sniper + SMG",
    "Sidearms + field equipment",
    "Field equipment only (keep weapons)",
    "Demolitions: H-AT + shotgun",
    "Unique weapons: sniper + SMG",
];
pub const PISTOL:u32=0x18D5FA97;
pub const SMG:u32=0xC6E9A5C5;
pub const RIFLE:u32=0x39D5C192;
pub const SHOTGUN:u32=0x33431399;
pub const SNIPER:u32=0xB7BBD827;
pub const LMG:u32=0x451B04BC;
pub const LAUNCHER:u32=0xA27A4F9F;
pub const THROW:u32=0x5C4C5883;
pub const MELEE:u32=0xD49321D4;
#[derive(Clone,Debug)]
pub struct Item {pub hash:u32,pub ammo:u32,pub suppressor:Option<u32>}
#[derive(Clone,Debug)]
pub struct Plan {
    pub items:Vec<Item>,pub clear:Vec<u32>,
    pub identities:Vec<(u32,u32)>,pub retained:Vec<u32>,pub melee:Vec<u32>,
}
impl Plan {
    pub fn inventory_hash(&self,hash:u32)->u32 {
        self.identities.iter().find(|&&(definition,_)|definition==hash).map(|&(_,item)|item).unwrap_or(hash)
    }
    pub fn keeps_item(&self,hash:u32)->bool {self.retained.contains(&self.inventory_hash(hash))}
}
fn firearm(g:u32)->bool {[PISTOL,SMG,RIFLE,SHOTGUN,SNIPER,LMG,LAUNCHER].contains(&g)}
fn identity(w:&WeaponCatalogEntry)->u32 {if w.inventory_hash32!=0 {w.inventory_hash32}else{w.hash32}}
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

fn preferred(g:u32,silent:bool)->&'static [&'static str] {
    match (g,silent) {
        (PISTOL,true)=>&["Duke 1922"],
        (SNIPER,true)=>&["Shrewsbury SM-69","Shrewsbury SMS-01"],
        (PISTOL,_)=>&["Convict Kalinga .50","Couch Potato Mustang .357","Duke 1922"],
        (SMG,_)=>&["Chromium W-10","Crabshack VF5","Conspiracist Type 9"],
        (RIFLE,_)=>&["Clunker 556","Cockroach Xtreme 556","Cold War 556"],
        (SNIPER,_)=>&["Cruel Huntsman's SM-69","FIB SM-69","Shrewsbury SM-69"],
        (SHOTGUN,_)=>&["CPD Moreland 850","Darknite Drifter"],
        (LAUNCHER,_)=>&["Hauners H-AT"],
        _=>&[],
    }
}
fn add_slot(weapons:&[WeaponCatalogEntry],items:&mut Vec<Item>,g:u32,silent:bool,attachments:&[WeaponAttachmentEntry])->Result<(),String> {
    let available=|w:&&WeaponCatalogEntry| w.hash32!=0 && group(w)==g
        && !items.iter().any(|i|weapons.iter().find(|other|other.hash32==i.hash).is_some_and(|other|identity(other)==identity(w)))
        && (!silent || suppressor_for(w,attachments).is_some());
    let mut candidates:Vec<_>=weapons.iter().filter(available).collect();
    // Stable choices: catalogue scan order must not randomise a named loadout.
    candidates.sort_by(|a,b|a.name.cmp(&b.name).then(a.hash32.cmp(&b.hash32)));
    let Some(w)=preferred(g,silent).iter().find_map(|name|candidates.iter().find(|w|w.name.eq_ignore_ascii_case(name)).copied())
        .or_else(||candidates.first().copied()) else {
        return Err(format!("Required {} class 0x{g:08X} unavailable; existing weapons kept.",if silent {"suppressed"}else{"weapon"}));
    };
    items.push(Item {hash:w.hash32,ammo:if g==LAUNCHER {10}else{200},suppressor:if silent {suppressor_for(w,attachments)}else{None}});
    Ok(())
}
fn equipment(weapons:&[WeaponCatalogEntry])->Result<Vec<Item>,String> {
    let mut items=Vec::new();
    for (label,terms) in [("binoculars",&["binocular"][..]),("torch",&["torch","flashlight"][..]),("fishing rod",&["fishing rod","fishingrod","fishing_rod"][..])] {
        let mut candidates:Vec<_>=weapons.iter().filter(|w|w.hash32!=0 && terms.iter().any(|term|format!("{} {}",w.name,w.model_name).to_ascii_lowercase().contains(term))).collect();
        candidates.sort_by_key(|w|(w.hash32!=identity(w),w.hash32));
        let Some(w)=candidates.first() else {return Err(format!("Missing {label}; existing weapons kept. Rescan catalogue."));};
        items.push(Item {hash:w.hash32,ammo:0,suppressor:None});
    }
    Ok(items)
}
pub fn build_with_attachments(weapons:&[WeaponCatalogEntry],preset:u8,_seed:u64,attachments:&[WeaponAttachmentEntry])->Result<Plan,String> {
    if usize::from(preset)>=LABELS.len() {return Err("Unknown loadout.".into());}
    let tools=equipment(weapons)?;
    let mut items=Vec::new();
    let silent=preset==4;
    if preset!=9 {
        add_slot(weapons,&mut items,PISTOL,silent,attachments)?;
        if !silent {add_slot(weapons,&mut items,PISTOL,false,attachments)?;}
        let longs:&[u32]=match preset {
            0=>&[RIFLE,SHOTGUN],1=>&[SNIPER,RIFLE],2=>&[SHOTGUN,SMG],
            3=>&[LAUNCHER,RIFLE],4=>&[SNIPER],5=>&[SMG,SHOTGUN],
            6=>&[RIFLE,LMG],7|11=>&[SNIPER,SMG],8=>&[],10=>&[LAUNCHER,SHOTGUN],_=>unreachable!(),
        };
        for &g in longs {add_slot(weapons,&mut items,g,silent,attachments)?;}
        // One knife, preserving every melee item already owned at execution time.
        let mut knives:Vec<_>=weapons.iter().filter(|w|w.hash32!=0 && group(w)==MELEE && knife(w)).collect();
        knives.sort_by_key(|w|(w.hash32!=identity(w),w.hash32));
        if let Some(w)=knives.first() {items.push(Item {hash:w.hash32,ammo:0,suppressor:None});}
        // Deliberate utility explosives, not every throwable in the internal catalogue.
        if !silent {
            for term in ["grenade","molotov"] {
                let mut candidates:Vec<_>=weapons.iter().filter(|w|w.hash32!=0 && group(w)==THROW && w.name.to_ascii_lowercase().contains(term)).collect();
                candidates.sort_by_key(|w|(w.hash32!=identity(w),w.hash32));
                if let Some(w)=candidates.first() {if !items.iter().any(|i|weapons.iter().find(|old|old.hash32==i.hash).is_some_and(|old|identity(old)==identity(w))) {
                    items.push(Item {hash:w.hash32,ammo:10,suppressor:None});
                }}
            }
        }
    }
    items.extend(tools);
    let clear=if preset==9 {Vec::new()}else {weapons.iter().filter(|w|firearm(group(w))).map(identity).filter(|&h|h!=0).collect::<std::collections::BTreeSet<_>>().into_iter().collect()};
    let retained=weapons.iter().filter(|w|field_tool(w)||matches!(group(w),MELEE|THROW)).map(identity).collect();
    let identities=weapons.iter().map(|w|(w.hash32,identity(w))).collect();
    let melee=weapons.iter().filter(|w|group(w)==MELEE && !field_tool(w)).map(identity).collect();
    Ok(Plan {items,clear,identities,retained,melee})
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
mod tests {
 use super::*;
 fn w(hash:u32,base:u32,g:u32,name:&str)->WeaponCatalogEntry {WeaponCatalogEntry {
  name:name.into(),model_name:String::new(),category:String::new(),has_display_name:true,
  hash32:hash,inventory_hash32:base,award_hash32:0,ammo_hash32:0,ammo_award_hash32:0,ammo_types:0,
  weapon_group:g,is_firearm:firearm(g),in_inv_db:true,free_award:true,cat_direct_ok:true,has_degradation:false,
 }}
 fn catalog()->Vec<WeaponCatalogEntry> {vec![
  w(1,1,PISTOL,"Duke 1922"),w(2,2,PISTOL,"Fairview Kalinga .50"),w(102,2,PISTOL,"Convict Kalinga .50"),
  w(3,3,RIFLE,"Duke 556"),w(103,3,RIFLE,"Clunker 556"),w(4,4,SHOTGUN,"CPD Moreland 850"),
  w(5,5,SMG,"Chromium W-10"),w(6,6,SNIPER,"Shrewsbury SM-69"),w(106,6,SNIPER,"Cruel Huntsman's SM-69"),
  w(7,7,LMG,"Machine Gun"),w(8,8,LAUNCHER,"Hauners H-AT"),w(9,9,MELEE,"Bushcraft Knife"),w(10,10,MELEE,"Bat"),
  w(11,11,THROW,"Grenade"),w(12,12,THROW,"Molotov"),w(13,13,MELEE,"Binoculars"),w(14,14,MELEE,"Torch"),w(15,15,MELEE,"Fishing Rod")
 ]}
 fn parts()->Vec<WeaponAttachmentEntry> {vec![WeaponAttachmentEntry {name:"Suppressor".into(),slot_kind:String::new(),item_hash32:77,cat_hash32:0,is_physical_comp:true}]}
 #[test] fn all_presets_have_distinct_inventory_items_and_only_clear_firearms() {
  let c=catalog();
  for preset in 0..LABELS.len() as u8 {
   let p=build_with_attachments(&c,preset,0,&parts()).unwrap();
   let ids=p.items.iter().map(|i|p.inventory_hash(i.hash)).collect::<std::collections::BTreeSet<_>>();
   assert_eq!(ids.len(),p.items.len(),"preset {preset}");
   for tool in [13,14,15] {assert!(ids.contains(&tool));assert!(p.keeps_item(tool));}
   for retained in 9..=15 {assert!(!p.clear.contains(&retained));}
   assert_eq!(p.clear.iter().filter(|&&h|h==2).count(),usize::from(preset!=9));
   let firearm_items=p.items.iter().filter_map(|i|c.iter().find(|w|w.hash32==i.hash)).filter(|w|firearm(group(w))).collect::<Vec<_>>();
   assert!(firearm_items.iter().filter(|w|group(w)==PISTOL).count()<=2);
   assert!(firearm_items.iter().filter(|w|group(w)!=PISTOL).count()<=2);
  }
 }
 #[test] fn suppressed_set_has_only_requested_suppressed_firearms() {
  let p=build_with_attachments(&catalog(),4,0,&parts()).unwrap();
  let guns=p.items.iter().filter(|i|i.ammo!=0).collect::<Vec<_>>();
  assert_eq!(guns.iter().map(|i|i.hash).collect::<Vec<_>>(),vec![1,6]);
  assert!(guns.iter().all(|i|i.suppressor==Some(77)));
 }
 #[test] fn missing_tool_or_class_aborts_before_returning_a_clear_plan() {
  let mut c=catalog();c.retain(|w|w.hash32!=15);
  for preset in 0..12 {assert!(build_with_attachments(&c,preset,0,&parts()).unwrap_err().contains("fishing rod"));}
  let mut c=catalog();c.retain(|w|group(w)!=LMG);
  assert!(build_with_attachments(&c,6,0,&parts()).is_err());
 }
 #[test] fn sets_are_stable_and_equipment_only_keeps_every_weapon() {
  let c=catalog();let a=build_with_attachments(&c,3,0,&parts()).unwrap();
  let mut reversed=c.clone();reversed.reverse();let b=build_with_attachments(&reversed,3,99,&parts()).unwrap();
  assert_eq!(a.items.iter().map(|i|i.hash).collect::<Vec<_>>(),b.items.iter().map(|i|i.hash).collect::<Vec<_>>());
  for wanted in [8,103] {assert!(a.items.iter().any(|i|i.hash==wanted));}
  let tools=build_with_attachments(&c,9,0,&parts()).unwrap();assert_eq!(tools.items.len(),3);assert!(tools.clear.is_empty());
 }
 #[test] fn preset_and_base_share_ownership_but_retention_is_not_firearm_storage() {
  let p=build_with_attachments(&catalog(),0,0,&parts()).unwrap();
  assert_eq!(p.inventory_hash(102),2);assert_eq!(p.inventory_hash(103),3);
  assert!(!p.keeps_item(102));assert!(p.keeps_item(9));assert!(p.keeps_item(11));assert!(p.keeps_item(13));
  assert!(p.melee.contains(&9));assert!(p.melee.contains(&10));assert!(!p.melee.contains(&13));
 }
}
