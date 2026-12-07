//! Managed creation for exact native vehicle presets. Native signatures fail closed.
use super::*;
struct Slot { state: AtomicU32, entity: AtomicU64, identity: AtomicU32, warp: AtomicBool, token:AtomicU32, hash:AtomicU64, arrived:AtomicU64, world_added:AtomicBool }
impl Slot { const fn new()->Self { Self { state:AtomicU32::new(0),entity:AtomicU64::new(0),identity:AtomicU32::new(0),warp:AtomicBool::new(false),token:AtomicU32::new(0),hash:AtomicU64::new(0),arrived:AtomicU64::new(0),world_added:AtomicBool::new(false) } } }
static SLOTS: [Slot;32] = [const { Slot::new() };32];
#[repr(C)]
struct Capture { index: usize }
#[repr(C)]
struct Callback { data: *const Capture, invoke: extern "system" fn(*const Capture,u64,u64), copy: extern "system" fn(*mut Capture,*const Capture), destroy: extern "system" fn() }
#[repr(C,align(32))]
struct Params([u8;0x800]);
extern "system" fn copy(dst:*mut Capture,src:*const Capture) { unsafe { std::ptr::copy_nonoverlapping(src,dst,1); } }
extern "system" fn noop() {}
extern "system" fn completed(c:*const Capture,_:u64,entity:u64) {
    let index=unsafe { (*c).index };
    let Some(slot)=SLOTS.get(index) else { return };
    let id=entity.checked_add(0x9c).and_then(|address| trainer::safe_read::<u32>(address as usize)).unwrap_or(0);
    slot.entity.store(if id!=0 {entity}else{0},Ordering::Relaxed);
    slot.identity.store(id,Ordering::Relaxed);
    slot.arrived.store(mono_now_ms(),Ordering::Relaxed);
    slot.state.store(if id!=0 {2}else{3},Ordering::Release);
}
extern "system" fn failed(c:*const Capture,_:u64,_:u64) {
    if let Some(slot)=SLOTS.get(unsafe {(*c).index}) { slot.state.store(3,Ordering::Release); }
}
pub(super) fn pending()->bool { SLOTS.iter().any(|s|s.state.load(Ordering::Acquire)!=0) }
fn code(base:u64,rva:u64,bytes:&[u8])->bool {
    bytes.iter().enumerate().all(|(i,b)|trainer::safe_read::<u8>((base+rva+i as u64) as usize)==Some(*b))
}
fn available(base:u64)->bool {
    [(86530736u64,&[0x56,0x57,0x53,0x48,0x83,0xec,0x30,0xc5,0xf8,0x29,0x74,0x24,0x20,0x31,0xc0][..]),
     (86530208,&[0xe9,0x2b,0,0,0,0xcc]),
     (86131056,&[0x48,0x85,0xc9,0x0f,0x85,7,0,0,0,0xc3]),
     (81379632,&[0xe9,0x1b,0,0,0,0xcc]),
     (19639472,&[0x41,0x56,0x56,0x57,0x55,0x53,0x48,0x81,0xec,0x80,1,0,0,0x8b,0x99,0xd8]),
     (33028560,&[0x31,0xd2,0xe9,0x69,0x60,0x30,3,0xcc]),
     (7938224,&[0x48,0x81,0xec,0x88,0,0,0,0xc4,0xc1,0x7c,0x10,1,0x4c,0x8d,0x4c,0x24]),
     (84525232,&[0x48,0x83,0xec,0x58,0x31,0xc0,0x44,0x88,0x4c,0x24,0x28,0x45,0x31,0xc9,0x66,0xc7,0x44,0x24,0x30,0xff,0xff,0xc7,0x44,0x24])]
        .iter().all(|(r,b)|code(base,*r,b))
}
fn definition_index(base:u64,hash:u32)->Option<u32> {
    let db=trainer::safe_read::<u64>((base+0xa9ec8e0) as usize)?;
    if db<0x10000 { return None; }
    let table=db+2*0x38+0x30;
    let count=trainer::safe_read::<u16>((table+0x10) as usize)? as usize;
    let ptr=trainer::safe_read::<u64>((table+8) as usize)?;
    if count==0 || count>32768 || ptr<0x10000 { return None; }
    let (mut lo,mut hi)=(0,count);
    while lo<hi {
        let mid=(lo+hi)/2;
        let value=trainer::safe_read::<u32>((ptr+mid as u64*8) as usize)?;
        if value<hash {lo=mid+1}else{hi=mid}
    }
    if lo==count || trainer::safe_read::<u32>((ptr+lo as u64*8) as usize)?!=hash {return None;}
    trainer::safe_read::<u32>((ptr+lo as u64*8+4) as usize).filter(|&i|i<32768)
}
unsafe fn cleanup(base:u64,p:&mut Params) {
    p.0[0x350..0x358].copy_from_slice(&0x16u64.to_le_bytes());
    let sub:extern "system" fn(*mut u8)=unsafe {std::mem::transmute((base+86530208) as usize)};
    sub(unsafe {p.0.as_mut_ptr().add(0x280)});
    p.0[0x158..0x160].copy_from_slice(&0x10u64.to_le_bytes());p.0[0x144..0x148].fill(0);
    let free:extern "system" fn(u64)=unsafe {std::mem::transmute((base+81379632) as usize)};
    let a=u64::from_le_bytes(p.0[0x148..0x150].try_into().unwrap());if a!=0 {free(a)}
    p.0[0x140..0x144].fill(0);p.0[0x148..0x150].fill(0);
    let release:extern "system" fn(u64)=unsafe {std::mem::transmute((base+86131056) as usize)};
    release(u64::from_le_bytes(p.0[0x130..0x138].try_into().unwrap()));
    p.0[0xcc..0xd0].fill(0);
    let b=u64::from_le_bytes(p.0[0xd0..0xd8].try_into().unwrap());if b!=0 {free(b)}
}
pub(super) fn start(base:u64,rvas:&RvaTable,hash:u64,preset:u32,warp:bool,pin_token:&mut u32)->bool {
    if !available(base) {tracing::warn!("Native vehicle preset: engine signature mismatch");return false;}
    let Some(index)=definition_index(base,preset) else {tracing::warn!(preset,"Native vehicle preset definition unavailable");return false;};
    let model=resolve_model_id_any(base,rvas,hash);
    if model&0x3fffff==0x3fffff {return false;}
    let Some(ped)=read_local_ped(base,rvas) else {return false;};
    let Some((right,fwd,up,mut pos))=trainer::read_entity_basis_and_pos(ped,rvas) else {return false;};
    pos[0]+=fwd[0]*6.0;pos[1]+=fwd[1]*6.0;pos[2]+=0.5;
    if !right.iter().chain(fwd.iter()).chain(up.iter()).chain(pos.iter()).all(|v|v.is_finite()) {return false;}
    let Some((slot_index,slot))=SLOTS.iter().enumerate().find(|(_,s)|s.state.compare_exchange(0,1,Ordering::AcqRel,Ordering::Relaxed).is_ok()) else {return false;};
    slot.warp.store(warp,Ordering::Relaxed);
    slot.hash.store(hash,Ordering::Relaxed);slot.world_added.store(false,Ordering::Relaxed);
    let mut p=Params([0;0x800]);
    let ctor:extern "system" fn(*mut u8)=unsafe {std::mem::transmute((base+86530736) as usize)};
    ctor(p.0.as_mut_ptr());
    p.0[0x630..0x634].copy_from_slice(&model.to_le_bytes());
    p.0[0x634..0x63c].copy_from_slice(&0x0000000500000004u64.to_le_bytes());
    p.0[0x644..0x646].copy_from_slice(&6u16.to_le_bytes());
    for (offset,values) in [(0x650,right),(0x660,fwd),(0x670,up),(0x680,pos)] {
        for (i,value) in values.iter().take(3).enumerate() {p.0[offset+i*4..offset+i*4+4].copy_from_slice(&value.to_le_bytes());}
    }
    p.0[0x730..0x732].copy_from_slice(&0x10u16.to_le_bytes());
    for off in [0x691,0x693,0x694,0x696,0x6c6,0x695,0x277] {p.0[off]=1;}
    p.0[0x6e0]=9;
    p.0[0x2d8..0x2dc].copy_from_slice(&index.to_le_bytes());
    p.0[0x2dc..0x2e0].copy_from_slice(&u32::MAX.to_le_bytes());
    let counter=trainer::safe_read::<u32>((base+0xa21b750) as usize).unwrap_or(0).wrapping_add(1);
    let _=trainer::safe_write::<u32>((base+0xa21b750) as usize,counter);
    p.0[0x2d0..0x2d4].copy_from_slice(&counter.to_le_bytes());
    p.0[0x69c..0x6a0].copy_from_slice(&counter.wrapping_mul(0x9e3779b9).max(1).to_le_bytes());
    let prepare:extern "system" fn(*mut u8)=unsafe {std::mem::transmute((base+19639472) as usize)};
    prepare(p.0.as_mut_ptr());
    let valid:extern "system" fn(*const u8)->u8=unsafe {std::mem::transmute((base+33028560) as usize)};
    if valid(p.0.as_ptr())==0 {unsafe{cleanup(base,&mut p)};slot.state.store(0,Ordering::Release);return false;}
    let capture=Capture{index:slot_index};
    let success=Callback{data:&capture,invoke:completed,copy,destroy:noop};
    let failure=Callback{data:&capture,invoke:failed,copy,destroy:noop};
    let options=Params([0;0x800]);
    let create:extern "system" fn(*const Callback,*const Callback,*mut u8,*const u8)->i32=unsafe {std::mem::transmute((base+7938224) as usize)};
    slot.token.store(std::mem::take(pin_token),Ordering::Release);
    let job=create(&success,&failure,p.0.as_mut_ptr(),options.0.as_ptr());
    unsafe{cleanup(base,&mut p)};
    if job == -1 && slot.state.load(Ordering::Acquire)==1 {slot.state.store(3,Ordering::Release);}
    tracing::info!(preset,index,job,"Native vehicle preset creation submitted; appearance not yet verified");
    job != -1
}
pub(super) fn step(base:u64,rvas:&RvaTable) {
    for slot in &SLOTS {
        let state=slot.state.load(Ordering::Acquire);
        if state==2 {
            let veh=slot.entity.load(Ordering::Relaxed);let identity=slot.identity.load(Ordering::Relaxed);
            let model=trainer::safe_read::<u64>((veh+0x20) as usize).filter(|&p|p>0x10000);
            let same_model=model.and_then(|p|trainer::safe_read::<u64>((p+0x60) as usize))==Some(slot.hash.load(Ordering::Relaxed));
            if trainer::safe_read::<u32>((veh+rvas.ped_entity_id) as usize)==Some(identity) && identity!=0 && same_model {
                let elapsed=mono_now_ms().saturating_sub(slot.arrived.load(Ordering::Relaxed));
                let physics=trainer::safe_read::<u64>((veh+0x38) as usize).unwrap_or(0)>0x10000;
                let drawable=trainer::safe_read::<u64>((veh+0x28) as usize).unwrap_or(0)>0x10000;
                if physics && !slot.world_added.load(Ordering::Relaxed) {
                    // The managed factory's callback precedes world registration. Finalize
                    // once after its resource graph exists, as the native caller does.
                    let add:extern "system" fn(u64,u32,u8,u8)->u64=unsafe {std::mem::transmute((base+84525232) as usize)};
                    let scene=trainer::safe_read::<u32>((base+0xab45df0) as usize).unwrap_or(0);
                    add(veh,scene,0,0);slot.world_added.store(true,Ordering::Relaxed);
                }
                if elapsed<1000 || (!physics || !drawable) && elapsed<5000 {continue;}
                if !physics || !drawable {slot.state.store(3,Ordering::Release);continue;}
                let warp=slot.warp.load(Ordering::Relaxed);
                DIAG_LAST_SPAWNED_VEH.store(veh,Ordering::Relaxed);
                drop_vehicle_in_front_of_player(base,rvas,veh,warp);
                let _=bypass_vehicle_immobilizer(base,rvas,veh,false);
                if warp {let _=warp_local_ped_into_vehicle_reliable(base,rvas,veh,0);}
                tracing::info!(veh,"Native vehicle preset entity created; exact appearance requires visual verification");
            }
            let mut token=slot.token.swap(0,Ordering::AcqRel);release_str_request(base,rvas,&mut token);
            slot.state.store(0,Ordering::Release);
        } else if state==3 {
            let mut token=slot.token.swap(0,Ordering::AcqRel);release_str_request(base,rvas,&mut token);
            tracing::warn!("Native vehicle preset creation failed");slot.state.store(0,Ordering::Release);
        }
    }
}
#[cfg(test)] mod tests {
    use super::*;
    #[test] fn callback_capture_is_copied_and_publishes_identity_without_game_calls() {
        assert_eq!(std::mem::size_of::<Callback>(),32);
        assert_eq!(std::mem::size_of::<Capture>(),8);
        assert_eq!(std::mem::align_of::<Params>(),32);
        let source=Capture{index:31};let mut destination=Capture{index:0};
        copy(&mut destination,&source);assert_eq!(destination.index,31);
        let mut entity=[0u8;160];entity[0x9c..0xa0].copy_from_slice(&123u32.to_le_bytes());
        completed(&destination,0,entity.as_ptr() as u64);
        assert_eq!(SLOTS[31].state.load(Ordering::Acquire),2);
        assert_eq!(SLOTS[31].identity.load(Ordering::Relaxed),123);
        failed(&destination,0,0);assert_eq!(SLOTS[31].state.load(Ordering::Acquire),3);
        SLOTS[31].state.store(0,Ordering::Release);
    }
    #[test] fn absent_engine_signatures_reject_native_creation() {
        assert!(!available(0));
    }
}
