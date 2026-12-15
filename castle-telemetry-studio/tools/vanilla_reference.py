"""Build a conservative candidate-name catalogue, never a capture filter.

Run on the local per-SWF JPEXS script export of the vanilla data directory.
No script body, constant value or player record is copied to the catalogue.
"""
import re, argparse
from pathlib import Path
from collections import defaultdict

strong=set('health_max player_num e_pt p_type e_type fp_Magic fp_StandAnim health npc body_y magic_timer wander wander_timer combo_unlocks hit_function exp_next player_pt attack_pow shield helmet beefy'.split())
weak=set('x y speed direction active alive xp dying magicmode busy jumping running attacking power level agility poison focus body human sprite prey weapon shadow_pt melee target hit block hitby healthbar'.split())
direct=set('player_pt enemy_pt prey u_boss attacker p_player p_enemy'.split())
access=re.compile(r'(?<![\w.])([A-Za-z_$][\w$]*)\s*(?:\.\s*([\w$]+)|\["([A-Za-z_$][\w$]*)"\])\s*(\(?)')
func=re.compile(r'(?m)^\s*function\s+([\w$]+)\s*\(')
def inspect(root):
    found=defaultdict(set)
    movies=set()
    for source in sorted(root.rglob("*.as")):
        movie=source.relative_to(root).parts[0].lower().removesuffix(".swf")
        if not re.fullmatch(r'main|level\w+|e(?!nding|ndrank|ndofdemo)\w+|player(_new)?|horse|mount2|mount4|map(_new)?',movie):
            continue
        movies.add(movie)
        text=source.read_text(encoding="utf-8-sig",errors="replace")
        matches=list(func.finditer(text))
        for i,start in enumerate([0]+[m.start() for m in matches]):
            label=matches[i-1].group(1) if i else 'timeline'
            stop=matches[i].start() if i<len(matches) else len(text)
            body=text[start:stop]
            attrs=defaultdict(set)
            for name,key,quoted,call in access.findall(body):
                if name in ('_root','_global','Math','Key','String','System','Sound','Stage','_parent','p_game','game','loader','main','screen','Array','MovieClip','Mouse') or call:continue
                k=key or quoted
                if k.startswith('_') or k in ('prototype','length','constructor','__proto__','toString','valueOf'):continue
                attrs[name].add(k)
            for variable,keys in attrs.items():
                score=len(keys&strong)*3 + len(keys&weak)
                certain=variable in direct or re.fullmatch(r'[ep][0-9]+',variable)
                typical=variable in ('zone','u_temp','this','player','enemy','victim','boss','attacker','u_temp2') or variable.startswith("_loc")
                actor_function=re.search(r'(enemy|player|barbarian|knight|human|boss|cyclops|painter|troll|undead|soldier|magic|beefy|grappl|melee|medusa|wizard|warmach|rider|archer|scorpion|alien|thief|assassin|brute|dragon|minion|bandit|ninja|skeleton|impwalk|impdie|critter|damage|poison|freeze|stunn|falling|juggle|onfire|knockback)',label,re.I)
                if certain or (typical and (score>=3 or (variable=='zone' and (actor_function or score>=1)) or (actor_function and score>=1))):
                    for key in keys:found[key].add(movie)
            for k in re.findall(r'\.(?:player_pt|enemy_pt|prey|grappler|u_boss|captor|carrying|hitby|rider|p_target)\.([a-zA-Z]\w*)\b(?!\s*\()',body):
                found[k].add(movie)
    return found,movies
if __name__=='__main__':
    parser=argparse.ArgumentParser()
    parser.add_argument("scripts",type=Path)
    parser.add_argument("output",type=Path)
    a=parser.parse_args()
    names,movies=inspect(a.scripts)
    for k in ["wander","wander_timer","magic_timer","health","health_max","weapon"]:
        if k not in names:raise SystemExit("Expected a complete vanilla export including MAIN")
    print(len(names),"candidate keys from",len(movies),"movies,",sum(1 for v in names.values() if "main" not in v),"outside MAIN")
    a.output.write_text(''.join(k+'\n' for k in sorted(names)),encoding="utf-8")

