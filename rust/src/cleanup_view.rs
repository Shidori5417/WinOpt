use crate::{cleanup_report::*,panels::fold,theme::*};
use eframe::egui::*;
use std::collections::BTreeSet;
pub const MAX_SUGGESTED:usize=100;
pub fn suggest(files:&[Candidate],shown:&[usize],now:i64)->Vec<usize>{
 let mut items:Vec<_>=shown.iter().copied().filter(|&i|{
 let f=&files[i];
 f.enabled && f.group=="Geçici dosyalar" && f.modified<now-30*86400 && f.bytes>=1<<20 && std::path::Path::new(&f.path).extension().is_some_and(|s|s.eq_ignore_ascii_case("tmp"))
 }).collect();
 items.sort_unstable_by_key(|&i|(std::cmp::Reverse(files[i].bytes),files[i].modified,i));
 items.truncate(MAX_SUGGESTED);items
}
