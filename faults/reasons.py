import subprocess,re
R='./crates/'
O='solo-bots/src/observe.rs'; A='phase-ai/src/answers.rs'; P='solo-bots/src/play.rs'; H='engine/src/game/hand_card.rs'
faults=[
('the turn of the discard has no reason',O,'|| self.thrown_away.get(&seen.id) == Some(&own_turns(state))','|| false','observe'),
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
