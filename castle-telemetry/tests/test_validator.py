import importlib.util,json,tempfile,unittest
from pathlib import Path
spec=importlib.util.spec_from_file_location('v',Path(__file__).parents[1]/'tools/validate_log.py');v=importlib.util.module_from_spec(spec);spec.loader.exec_module(v)
class Validator(unittest.TestCase):
    def run_log(self,items):
        with tempfile.TemporaryDirectory() as d:
            p=Path(d)/'test.jsonl';p.write_text(''.join(json.dumps(x)+'\n' for x in items));return v.validate(p)
    def test_sampled_auxiliary_starts_do_not_mask_gameplay_gaps(self):
        for meta in [{'compact_copy':{'sampled_contexts':[3]}},{'auxiliary_ticks':False}]:
            def gaps(ctx,flags):
                rows=[dict(event='session',qpc_frequency=1000,**meta)]
                rows.extend(dict(event='tick_begin',tick=t,context=ctx,flags=flags,qpc=t*10) for t in (32,300))
                return any(w.startswith('Tick gap') for w in self.run_log(rows)['warnings'])
            self.assertFalse(gaps(3,0))
            self.assertTrue(gaps(10,1))
    def test_cannot_pass_empty_or_disabled(self):
        self.assertTrue(self.run_log([])['errors'])
        self.assertFalse(self.run_log([{'event':'disabled','reason':'hash'}])['milestone_present'])
    def test_milestone_requires_both_entities_and_paired_damage(self):
        base=[{'event':'session','qpc_frequency':1000},{'event':'hooks_installed'},{'event':'tick_begin','context':1,'tick':1,'qpc':1}]
        p={s:{'status':'ok','value':1} for s in ['x','y','health']}
        entities=[{'event':'entity','context':1,'tick':1,'role':role,'uid':1,'properties':p} for role in ['player','enemy']]
        entry={'event':'call_enter','call_id':1,'name':'f_Damage','argc':6,'args':[{'status':'ok'}]*6}
        exit={'event':'call_exit','call_id':1,'return':{'status':'ok','type':0x80000000}}
        self.assertFalse(self.run_log(base+entities+[entry])['milestone_present'])
        self.assertTrue(self.run_log(base+entities+[entry,exit])['milestone_present'])
        entities[1]['uid']=0
        self.assertFalse(self.run_log(base+entities+[entry,exit])['milestone_present'])
    def test_loss_is_visible(self):
        r=self.run_log([{'event':'session','qpc_frequency':1},{'event':'stats','seq':2,'dropped_records':3}])
        self.assertTrue(r['errors']);self.assertIn('dropped_records=3',r['warnings'])
    def test_short_damage_calls_are_valid_without_inventing_missing_arguments(self):
        items=[{'event':'session','qpc_frequency':1000},{'event':'hooks_installed'},
            {'event':'call_enter','call_id':1,'name':'f_Damage','argc':3,'args':[{'status':'ok'}]*3},
            {'event':'call_exit','call_id':1,'return':{'status':'ok','type':0x80000000}}]
        r=self.run_log(items)
        self.assertEqual(r['complete_damage_pairs_by_argc'],{3:1})
        self.assertEqual(r['milestone_evidence']['damage_pairs'],0)
    def test_scene_evidence_must_precede_and_match_snapshot(self):
        base=[{'event':'session','qpc_frequency':1000},{'event':'hooks_installed'},
            {'event':'tick_begin','context':1,'tick':1,'qpc':1}]
        scene={'event':'scene_state','context':1,'tick':1,'scene_id':1,'location':'map'}
        end={'event':'tick_end','context':1,'tick':1,'scene_id':1,'location':'map','flags':2,'players':0,'enemies':0}
        self.assertFalse(self.run_log(base+[scene,end])['errors'])
        self.assertTrue(self.run_log(base+[end])['errors'])
        end['location']='level';self.assertTrue(self.run_log(base+[scene,end])['errors'])
    def test_scene_name_status_and_rng_warnings(self):
        base=[{'event':'session','qpc_frequency':1000},{'event':'hooks_installed'},
            {'event':'tick_begin','context':1,'tick':1,'qpc':1}]
        shared={'context':1,'tick':1,'scene_id':1,'location':'map','scene':'mapsoulfly','scene_status':'loaded'}
        scene={'event':'scene_state',**shared}
        end={'event':'tick_end',**shared,'players':0,'enemies':0}
        result=self.run_log(base+[scene,end,{'event':'stats','rng_dropped':2}])
        self.assertFalse(result['errors'])
        self.assertEqual(result['snapshot_scenes'],{'mapsoulfly':1})
        self.assertIn('rng_dropped=2',result['warnings'])
        for field,value in [('scene','map'),('scene_status','loading')]:
            self.assertTrue(self.run_log(base+[scene,{**end,field:value}])['errors'])
if __name__=='__main__':unittest.main()
