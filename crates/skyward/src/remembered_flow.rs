//! Pure decisions for the remembered-credential flow; no device I/O.
#[derive(Clone,Debug,PartialEq,Eq)]
pub enum Attempt { None, Unlock { user:u32, credential:String } }
pub fn startup(enabled:bool, saved:Option<String>, first_locked_user:Option<u32>)->Attempt {
    if !enabled { return Attempt::None; }
    match (saved,first_locked_user) {
        (Some(credential),Some(user)) if !credential.is_empty()=>Attempt::Unlock{user,credential},
        _=>Attempt::None,
    }
}
pub fn should_save(enabled:bool, success:bool, attempted_user:u32, unlocked_user:u32, credential:&str)->bool {
    enabled && success && attempted_user==unlocked_user && !credential.is_empty()
}
#[cfg(test)]
mod tests {
 use super::*;
 #[test] fn disabled_or_missing_credentials_do_not_auto_unlock(){
  assert_eq!(startup(false,Some("secret".into()),Some(0)),Attempt::None);
  assert_eq!(startup(true,None,Some(0)),Attempt::None);
  assert_eq!(startup(true,Some(String::new()),Some(0)),Attempt::None);
 }
 #[test] fn stored_credential_is_tried_once_for_first_locked_user(){
  assert_eq!(startup(true,Some("secret".into()),Some(10)),Attempt::Unlock{user:10,credential:"secret".into()});
 }
 #[test] fn only_matching_success_with_switch_on_can_be_saved(){
  assert!(should_save(true,true,0,0,"secret"));
  assert!(!should_save(false,true,0,0,"secret"));
  assert!(!should_save(true,false,0,0,"secret"));
  assert!(!should_save(true,true,0,10,"secret"));
  assert!(!should_save(true,true,0,0,""));
 }
}