import subprocess,re,sys
p='./crates/solo-bots/src/summary.rs'
orig=open(p).read()
faults=[
('later middle','turns_to_win.len().saturating_sub(1) / 2','turns_to_win.len() / 2'),
('stalled games count','''        Ending::Won { .. } | Ending::LostToOwnCards { .. } | Ending::TurnLimit => true,
        Ending::Stalled { .. } | Ending::Crashed { .. } => false,''','''        Ending::Won { .. } | Ending::LostToOwnCards { .. } | Ending::TurnLimit | Ending::Stalled { .. } => true,
        Ending::Crashed { .. } => false,'''),
('1.96 for few games','.and_then(|index| FEW.get(index).copied())','.and_then(|index| FEW.get(index + 100).copied())'),
('first reason wins','card.and_then(|_| reasons.iter().find(by_effect))','card.and_then(|_| reasons.iter().find(by_effect).filter(|_| false))'),
('zero is clear','difference.value.abs() > margin','difference.value.abs() >= margin'),
('copies ignored','unmatched.swap_remove(at);','let _ = at;'),
('kept land is no land','land == LandDrop::NoLandInHand','land != LandDrop::Played'),
('unsorted numbers','        numbers.sort_unstable();\n',''),
('a loss counts as won','let percent_won = |turn: u32| if turn <= TURN_LIMIT { 100 } else { 0 };','let percent_won = |turn: u32| if turn <= TURN_LIMIT + 1 { 100 } else { 0 };'),
('opponents always the same','if opponents(first) == opponents(second) {','if opponents(first) == opponents(first) {'),
('least damage first','damage.sort_by_key(|card| std::cmp::Reverse(card.total));','damage.sort_by_key(|card| card.total);'),
('average over all seen','f64::from(turns) / f64::from(played)','f64::from(turns) / fates.len() as f64'),
]
try:
    for name,a,b in faults:
        assert orig.count(a)==1,(name,orig.count(a))
        open(p,'w').write(orig.replace(a,b))
        r=subprocess.run(['cargo','test','-p','solo-bots','--test','summary'],capture_output=True,text=True)
        out=r.stdout+r.stderr
        failed=re.findall(r'^test (\S+) \.\.\. FAILED',out,re.M)
        print(name,'->',failed or ('NOT NOTICED' if r.returncode==0 else 'no build: '+out[-400:]),flush=True)
finally:
    open(p,'w').write(orig)
