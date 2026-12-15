use super::*;
use artwork::World;
use tree::Tree;
type Placement = (bool, bool, Option<(u32, i32)>);
pub(super) fn build(w: &World, t: &Tree, rec: &[Value]) -> Vec<Placement> {
    ownership::Plan::build(w, t, rec)
        .info
        .into_iter()
        .map(|x| (x.external, x.stencil.is_some() || x.opacity <= 0., x.actor))
        .collect()
}
pub(super) fn key(v: &Value) -> Option<(u32, i32)> {
    ownership::actor_key(v)
}
#[path = "../src/gui/ownership.rs"]
mod ownership;
