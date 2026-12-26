import re
def sub(p,a,b):
    s=open(p).read(); assert s.count(a)==1,(p,s.count(a),a); open(p,'w').write(s.replace(a,b))
sub('crates/phase-ast/src/types/counter.rs','    entries.sort_unstable();\n','')
sub('crates/engine/src/game/effects/player_counter.rs','    drained.sort_unstable();\n','')
sub('crates/engine/src/game/replay.rs','                    self.nearby.insert(after_action_count, state.clone());\n','')
