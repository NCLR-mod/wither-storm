//! Bounded palette encoding for one rotating, genuinely removed block cluster.
//! A palette entry is a canonical block id with every original state property.
//! The payload contains only successful removals; it is never used to mutate terrain.
use std::collections::{HashMap,HashSet};
pub const MAX_VOXELS:usize=1024; // all supported spheres (radius <= 5.25) fit, without visual sampling
pub const MAX_WIRE_BYTES:usize=160*1024;
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct Shape{pub palette:Vec<String>,pub voxels:Vec<([i16;3],u16)>}
fn valid_entry(v:&str)->bool{
    if v.is_empty()||v.len()>512{return false;}
    let mut it=v.split(',');let Some(id)=it.next()else{return false;};
    let Some((ns,path))=id.split_once(':')else{return false;};
    let atom=|s:&str|!s.is_empty()&&s.bytes().all(|b|b.is_ascii_lowercase()||b.is_ascii_digit()||matches!(b,b'_'|b'-'|b'.'|b'/'|b':'));
    if !atom(ns)||!atom(path){return false;}
    let mut keys=HashSet::new();
    it.all(|prop|prop.split_once('=').is_some_and(|(k,v)|atom(k)&&atom(v)&&keys.insert(k)))
}
pub fn from_blocks(blocks:Vec<([i16;3],String)>)->Option<Shape>{
    if blocks.is_empty()||blocks.len()>MAX_VOXELS{return None}
    let mut palette=Vec::new();let mut by_name=HashMap::new();let mut seen=HashSet::new();let mut voxels=Vec::with_capacity(blocks.len());
    for (at,name) in blocks {
        if !valid_entry(&name)||at.iter().any(|v|!(-32..=32).contains(v))||!seen.insert(at){return None}
        let i=if let Some(&i)=by_name.get(&name){i}else{let i=palette.len()as u16;by_name.insert(name.clone(),i);palette.push(name);i};
        voxels.push((at,i));
    }
    Some(Shape{palette,voxels})
}
pub fn encode(id:u32,shape:&Shape)->Option<String>{
    if shape.palette.is_empty()||shape.voxels.is_empty()||shape.voxels.len()>MAX_VOXELS||shape.palette.len()>MAX_VOXELS{return None;}
    let mut s=format!("{id}|{}|",shape.palette.join(";"));
    for (idx,([x,y,z],p)) in shape.voxels.iter().enumerate(){
        if idx!=0{s.push(';');}
        use std::fmt::Write;write!(&mut s,"{x},{y},{z},{p}").ok()?;
    }
    (s.len()<=MAX_WIRE_BYTES).then_some(s)
}
pub fn decode(s:&str)->Option<(u32,Shape)>{
    if s.len()>MAX_WIRE_BYTES{return None;}
    let mut parts=s.split('|');let id=parts.next()?.parse().ok()?;
    let palette:Vec<String>=parts.next()?.split(';').map(str::to_owned).collect();
    if palette.is_empty()||palette.len()>MAX_VOXELS||palette.iter().any(|p|!valid_entry(p)){return None;}
    let data=parts.next()?;if parts.next().is_some(){return None;}
    let mut seen=HashSet::new();let mut voxels=Vec::new();
    for v in data.split(';'){
        if voxels.len()>=MAX_VOXELS{return None;}
        let mut p=v.split(',');let a:[i16;3]=[p.next()?.parse().ok()?,p.next()?.parse().ok()?,p.next()?.parse().ok()?];
        let idx:u16=p.next()?.parse().ok()?;
        if p.next().is_some()||a.iter().any(|x|!(-32..=32).contains(x))||idx as usize>=palette.len()||!seen.insert(a){return None;}
        voxels.push((a,idx));
    }
    if voxels.is_empty(){return None;}
    Some((id,Shape{palette,voxels}))
}
pub fn radius(shape:&Shape)->f64{
    shape.voxels.iter().map(|(p,_)|(p.iter().map(|x|(x.abs()as f64+0.5).powi(2)).sum::<f64>()).sqrt()).fold(1.0,f64::max)
}
#[cfg(test)] mod tests{
    use super::*;
    #[test]fn encodes_real_positions_and_states_without_discarding_members(){
        let s=from_blocks(vec![([0,0,0],"minecraft:oak_log,axis=x".into()),([1,0,0],"minecraft:oak_log,axis=x".into()),([0,1,0],"minecraft:oak_stairs,facing=east,half=top,waterlogged=false".into())]).unwrap();
        assert_eq!(s.palette.len(),2);assert_eq!(s.voxels.len(),3);
        assert_eq!(decode(&encode(17,&s).unwrap()),Some((17,s)));
    }
    #[test]fn full_maximum_sphere_round_trips(){
        let mut b=Vec::new();for x in -6i16..=6{for y in -6i16..=6{for z in -6i16..=6{if (x*x+y*y+z*z)as f64<=5.25*5.25{b.push(([x,y,z],"minecraft:stone".into()));}}}}
        assert!(b.len()>500&&b.len()<MAX_VOXELS);
        let s=from_blocks(b.clone()).unwrap();assert_eq!(decode(&encode(5,&s).unwrap()).unwrap().1.voxels.len(),b.len());assert!(radius(&s)>5.0);
    }
    #[test]fn rejects_outside_bounds_duplicates_and_unknown_palette_indices(){
        assert!(decode("1|minecraft:stone|0,0,0,1").is_none());
        assert!(decode("1|minecraft:stone|0,0,0,0;0,0,0,0").is_none());
        assert!(decode("1|minecraft:stone|33,0,0,0").is_none());
        assert!(from_blocks(vec![([1,2,3],"minecraft:stone,axis=x,axis=y".into())]).is_none());
    }
}
