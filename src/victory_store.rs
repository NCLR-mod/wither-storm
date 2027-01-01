use super::{logic::{self, VictoryRecord}, *};

// One bounded, persistent ledger per native level. This is not a global
// cross-dimension database; loaded levels learn the known session history.
static SAVE: AttachmentType<Vec<VictoryRecord>> = AttachmentType {
    namespace: "wither_storm",
    name: "victories_v1",
    default: Vec::new,
    codec: Some(AttachmentCodec { encode, decode }),
    copy_on_death: false,
    sync: false,
};

fn encode(records: &Vec<VictoryRecord>) -> Result<Compound, AttachmentError> {
    if records.len() > logic::VICTORY_HISTORY_LIMIT
        || records.iter().any(|r| r.owner == 0)
        || records.iter().enumerate().any(|(i,r)|records[..i].iter().any(|v|v.owner==r.owner))
    { return Err(AttachmentError::Decode); }
    Ok(Compound::from([(
        "records".into(),
        Tag::List(records.iter().map(|r|Tag::String(r.encode().as_str().into())).collect())
    )]))
}

fn decode(tag: &Compound) -> Result<Vec<VictoryRecord>, AttachmentError> {
    let Some(Tag::List(entries)) = comp_get(tag, "records") else { return Err(AttachmentError::Decode) };
    if entries.len() > logic::VICTORY_HISTORY_LIMIT { return Err(AttachmentError::Decode); }
    let mut records = Vec::with_capacity(entries.len());
    for entry in entries {
        let Tag::String(s) = entry else { return Err(AttachmentError::Decode) };
        // Exact record text is 34 ASCII characters. Validate before inserting.
        let text = s.to_string_lossy();
        let r=VictoryRecord::decode(&text).ok_or(AttachmentError::Decode)?;
        if records.iter().any(|v: &VictoryRecord| v.owner == r.owner) { return Err(AttachmentError::Decode); }
        records.push(r);
    }
    Ok(records)
}

/// Merge an older snapshot before the current snapshot, preserving the
/// newest records' order. A terminal victory can never revert to pending.
pub fn merge_older(older: &[VictoryRecord], newer: &[VictoryRecord]) -> Vec<VictoryRecord> {
    // Deduplicate both bounded snapshots before dropping old entries. Early
    // truncation could forget a terminal record matched late in the newer list.
    let mut out:Vec<VictoryRecord>=Vec::with_capacity(logic::VICTORY_HISTORY_LIMIT*2);
    for &entry in older.iter().chain(newer) {
        let mut r=entry;
        if r.owner==0 { continue; }
        if let Some(i)=out.iter().position(|v|v.owner==r.owner) {
            if out.remove(i).status==logic::VictoryStatus::Retired {
                r.status=logic::VictoryStatus::Retired;
            }
        }
        out.push(r);
    }
    if out.len()>logic::VICTORY_HISTORY_LIMIT {
        out.drain(..out.len()-logic::VICTORY_HISTORY_LIMIT);
    }
    out
}

pub fn read(s: &mut dyn AttachmentStore) -> Result<Option<Vec<VictoryRecord>>,AttachmentError> {
    SAVE.get_existing(s,Holder::Level)
}

/// Do not create empty data, repeatedly write identical data, or overwrite
/// a malformed/temporarily unavailable holder. Preserve the legacy fallback.
pub fn write_if_changed(
    s: &mut dyn AttachmentStore,
    previous: &Result<Option<Vec<VictoryRecord>>, AttachmentError>,
    current: &[VictoryRecord],
) -> Result<bool,AttachmentError> {
    let old=previous.as_ref().map_err(|_|AttachmentError::Decode)?;
    if current.is_empty() || old.as_deref()==Some(current) { return Ok(false); }
    SAVE.set(s,Holder::Level,current.to_vec())?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use logic::VictoryStatus::{CoreDestroyed as Pending, Retired};
    fn rec(owner:u128,status:logic::VictoryStatus)->VictoryRecord{VictoryRecord{owner,status}}

    #[test]
    fn native_level_ledger_round_trip_no_player_and_isolated_world() {
        let mut a=Attachments::default();
        let mut b=Attachments::default();
        let old=read(&mut a);
        assert_eq!(old,Ok(None));
        assert!(!write_if_changed(&mut a,&old,&[]).unwrap());
        assert!(a.to_nbt().is_empty());
        let list=vec![rec(5,Pending),rec(7,Retired)];
        assert!(write_if_changed(&mut a,&old,&list).unwrap());
        let saved=a.to_nbt();
        a=Attachments::from_nbt(saved.clone());
        let loaded=read(&mut a);
        assert_eq!(loaded,Ok(Some(list.clone())));
        assert_eq!(read(&mut b),Ok(None));
        assert!(!write_if_changed(&mut a,&loaded,&list).unwrap());
        assert_eq!(a.to_nbt(),saved);
    }
    #[test]
    fn backwards_compatible_old_snapshot_cannot_demote_or_evict_recent() {
        let current=(101..=164).map(|id|rec(id,Pending)).collect::<Vec<_>>();
        let older=(1..=64).map(|id|rec(id,Retired)).collect::<Vec<_>>();
        assert_eq!(merge_older(&older,&current),current);
        // A stale terminal state for an existing owner is still authoritative,
        // including when a full older snapshot precedes the current snapshot.
        let old=vec![rec(101,Retired),rec(164,Retired)];
        let merged=merge_older(&old,&current);
        assert_eq!(merged.first(),Some(&rec(101,Retired)));
        assert_eq!(merged.last(),Some(&rec(164,Retired)));
        assert_eq!(merge_older(&old,&merged),merged);
        assert_eq!(merge_older(&[rec(101,Pending)],&merged),merged);
        let mut full_old=vec![rec(164,Retired)];
        full_old.extend((1..=63).map(|id|rec(id,Pending)));
        let full=merge_older(&full_old,&current);
        assert_eq!(full.last(),Some(&rec(164,Retired)));
        assert_eq!(full.len(),64);
        assert_eq!(merge_older(&full_old,&full),full);
    }
    #[test]
    fn corruption_is_rejected_without_overwriting_saved_data() {
        let mut a=Attachments::from_nbt(Compound::from([
            ("wither_storm".into(),Tag::Compound(Compound::from([
                ("victories_v1".into(),Tag::Compound(Compound::from([
                    ("value".into(),Tag::Compound(Compound::from([
                        ("records".into(),Tag::List(vec![Tag::String("invalid".into())]))
                    ])))
                ])))
            ])))
        ]));
        let before=a.to_nbt();
        let old=read(&mut a);
        assert!(old.is_err());
        assert!(write_if_changed(&mut a,&old,&[rec(1,Retired)]).is_err());
        assert_eq!(a.to_nbt(),before);
        assert!(encode(&vec![rec(0,Pending)]).is_err());
        assert!(encode(&vec![rec(1,Pending),rec(1,Retired)]).is_err());
        assert!(encode(&(1..=65).map(|id|rec(id,Retired)).collect()).is_err());
    }
}
