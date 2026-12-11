#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Filter { #[default] All, Applications, Folders, Videos, Images, Other }
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entry { pub path:String, pub relative:String, pub bytes:u64, pub kind:u8 }
pub type FileBackupEntry = Entry;
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Selection { pub filter:Filter, pub page:usize, pub checked:std::collections::BTreeSet<usize>, pub entries:Vec<Entry> }
impl Selection {
 pub fn visible_indices(&self)->Vec<usize>{self.entries.iter().enumerate().filter_map(|(i,e)|{let ok=match self.filter{Filter::All=>true,Filter::Applications=>e.kind==3,Filter::Folders=>e.kind==4,Filter::Videos=>e.kind==2,Filter::Images=>e.kind==1,Filter::Other=>e.kind==0};ok.then_some(i)}).collect()}
 pub fn set_filter(&mut self,f:Filter){self.filter=f;self.page=0;}
 pub fn toggle(&mut self,i:usize){if i<self.entries.len()&&!self.checked.insert(i){self.checked.remove(&i);}}
 pub fn toggle_all_visible(&mut self){let v=self.visible_indices();if v.iter().all(|i|self.checked.contains(i)){for i in v{self.checked.remove(&i);}}else{self.checked.extend(v);}}
 pub fn selected(&self)->Vec<Entry>{self.checked.iter().filter_map(|i|self.entries.get(*i).cloned()).collect()}
 pub fn total_selected_bytes(&self)->Option<u64>{self.selected().iter().try_fold(0u64,|sum,e|sum.checked_add(e.bytes))}
}
#[cfg(test)]
mod tests {
 use super::*;
 #[test] fn selections_survive_category_changes() {
  let mut s=Selection { entries:vec![Entry{path:"/sdcard/a.jpg".into(),relative:"a.jpg".into(),bytes:1,kind:1},Entry{path:"/sdcard/v.mp4".into(),relative:"v.mp4".into(),bytes:2,kind:2}],..Selection::default()};
  s.set_filter(Filter::Images);s.toggle(0);s.set_filter(Filter::Videos);s.toggle(1);
  assert_eq!(s.selected().len(),2);assert_eq!(s.total_selected_bytes(),Some(3));
 }
}
