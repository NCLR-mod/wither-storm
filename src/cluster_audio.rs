//! CWSM 3.5 added block breaking sounds for small block clusters.
//! NCLR reads each actual removed state's native sound type; no hard-coded
//! material lookup, extra particles, item deletion or additional terrain scan.
use super::*;
const WINDOW_TICKS:u64=5;
const MAX_PER_WINDOW:u8=4;
#[derive(Default)]
struct Budget{window:Option<u64>,used:u8}
impl Budget{
    fn claim(&mut self,now:u64,removed:u64)->bool{
        if removed!=1{return false}
        let window=now/WINDOW_TICKS;
        if self.window!=Some(window){self.window=Some(window);self.used=0;}
        if self.used>=MAX_PER_WINDOW{return false}
        self.used+=1;true
    }
}
static BUDGET:LazyLock<Mutex<Budget>>=LazyLock::new(||Mutex::new(Budget::default()));
// Vanilla break-volume and pitch factors given by NCLR's sound_type contract.
fn params(volume:f32,pitch:f32)->Option<(f32,f32)>{
    if !volume.is_finite()||!pitch.is_finite()||volume<0.||pitch<0.{return None}
    let v=volume*0.5+0.5;let p=pitch*0.8;
    if v.is_finite()&&p.is_finite(){Some((v,p))}else{None}
}
pub(crate) fn small_break(host:&mut dyn ServerHost,level:LevelRef,pos:[f64;3],state:BlockState,removed:u64){
    // Reserve the globally bounded budget before host metadata calls. Even an
    // unknown state cannot cause repeated sound attempts in a storm burst.
    if !pos.iter().all(|v|v.is_finite()){return}
    let now=*lock(&TICK_COUNTER);
    if !lock(&BUDGET).claim(now,removed){return}
    let Some(sound)=host.block_states().sound(state)else{return};
    let Some((volume,pitch))=params(sound.volume,sound.pitch)else{return};
    if sound.break_sound.is_empty(){return}
    play_block_sound(host,level,&sound.break_sound,pos,volume,pitch);
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn only_single_real_removal_plays_and_bursts_are_bounded(){
        let mut b=Budget::default();
        assert!(!b.claim(20,0));assert!(!b.claim(20,2));assert!(!b.claim(20,64));
        assert!((0..4).all(|_|b.claim(20,1)));assert!(!b.claim(20,1));assert!(!b.claim(24,1));
        assert!(b.claim(25,1));assert!(b.claim(0,1)); // restarted tick counter
    }
    #[test]fn actual_material_sound_params_match_vanilla_break_factors(){
        assert_eq!(params(1.,1.),Some((1.,0.8)));
        assert_eq!(params(0.5,1.25),Some((0.75,1.)));
        assert!(params(f32::NAN,1.).is_none());assert!(params(1.,f32::INFINITY).is_none());
        assert!(params(-1.,1.).is_none());assert!(params(1.,-1.).is_none());
    }
}
