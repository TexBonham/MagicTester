import subprocess,re
R='./crates/'
O='solo-bots/src/observe.rs'; A='phase-ai/src/answers.rs'; P='solo-bots/src/play.rs'; H='engine/src/game/hand_card.rs'
faults=[
('only the last moment',O,'HandCardStatus::CannotPay if earlier.iter().any(payable)','HandCardStatus::CannotPay if earlier.iter().take(0).any(payable)','observe'),
('only the first and the last moment',O,'HandCardStatus::CannotPay if earlier.iter().any(payable)','HandCardStatus::CannotPay if earlier.iter().take(1).any(payable)','observe'),
('nothing is thrown away',O,'self.thrown_away.insert(*object_id, turn);','let _ = (object_id, turn);','observe'),
('the turn of the discard has no reason',O,'|| self.thrown_away.get(&seen.id) == Some(&own_turns(state))','|| false','observe'),
('thrown away and brought back is stuck',O,'objects.get(&seen.id).is_some_and(is_gone)','objects.get(&seen.id).is_some_and(|object| is_gone(object) || true)','observe'),
('the card of the last turn is stuck',O,'return seen.on < own_turns;','return seen.on <= own_turns;','observe'),
('the last reason',O,'.max_by_key(|(at, reason)| (reasons.iter().filter(|other| other == reason).count(), *at))','.max_by_key(|(at, _)| *at)','observe'),
('no look at the land',O,'if can_play_land_now(last, PLAYER, card) {','if false && can_play_land_now(last, PLAYER, card) {','observe'),
('damage wraps around',O,'total.saturating_add(*amount)','total.wrapping_add(*amount)','observe'),
('a land is worth an answer',A,'types.iter().any(|kind| *kind != CoreType::Land) || only_hits_lands(filter)','!types.is_empty() || only_hits_lands(filter)','observe'),
('no spell only hits lands',A,'types.iter().any(|kind| *kind != CoreType::Land) || only_hits_lands(filter)','types.iter().any(|kind| *kind != CoreType::Land) || (false && only_hits_lands(filter))','observe'),
('an Aura on a graveyard is an answer',A,'.filter(|enchant| is_in_play(enchant))?;','?;','observe'),
('tokens first are no use',A,'if answer == AnswerTargets::NotAnAnswer && serves_the_caster(step) {','if false && serves_the_caster(step) {','observe'),
('nothing acts on entering',A,'is_there_for_that.then_some(entering)','(false && is_there_for_that).then_some(entering)','observe'),
('control is no burden',A,'(takes_it_away || aura_polarity(object) == EffectPolarity::Harmful)','(takes_it_away && false || aura_polarity(object) == EffectPolarity::Harmful)','observe'),
('no shrinking',A,'} if shrinks(power, toughness) => all(target),','} if false && shrinks(power, toughness) => all(target),','observe'),
('names as in the list',P,'.or(face)\n','.or(face).filter(|_| false)\n','play'),
('an X of 0 will do',H,'!object.mana_cost.has_x()\n','true || !object.mana_cost.has_x()\n','observe'),
]
for name,f,a,b,test in faults:
    p=R+f; orig=open(p).read()
    if orig.count(a)!=1: print(name,'-> NOT FOUND',orig.count(a),flush=True); continue
    try:
        open(p,'w').write(orig.replace(a,b))
        r=subprocess.run(['cargo','test','-p','solo-bots','--test',test],capture_output=True,text=True)
        out=r.stdout+r.stderr
        failed=re.findall(r'^test (\S+) \.\.\. FAILED',out,re.M)
        print(name,'->',failed or ('NOT NOTICED' if r.returncode==0 else 'no build: '+out[-600:]),flush=True)
    finally: open(p,'w').write(orig)
