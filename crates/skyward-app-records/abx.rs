//! Bounded ABX reader emitting XML for the read-only package parser.
use anyhow::{bail, ensure, Context, Result};
use std::io::{Cursor, Read};
struct Decoder<'a> { input: Cursor<&'a [u8]>, strings: Vec<String> }
impl Decoder<'_> {
    fn bytes(&mut self, n: usize) -> Result<Vec<u8>> {
        ensure!(n <= 16 * 1024 * 1024, "ABX field too large");
        let mut bytes=vec![0;n];self.input.read_exact(&mut bytes).context("truncated ABX")?;Ok(bytes)
    }
    fn num(&mut self,n:usize)->Result<u64>{Ok(self.bytes(n)?.into_iter().fold(0,|v,b|(v<<8)|u64::from(b)))}
    fn utf(&mut self)->Result<String>{
        let n=self.num(2)? as usize;let raw=self.bytes(n)?;let mut units=Vec::new();let mut i=0;
        while i<raw.len(){let a=raw[i];i+=1;
            let unit=if a<0x80 {ensure!(a!=0,"invalid modified UTF-8");u16::from(a)}
            else if a&0xe0==0xc0 {ensure!(i<raw.len()&&raw[i]&0xc0==0x80,"invalid modified UTF-8");let v=(u16::from(a&31)<<6)|u16::from(raw[i]&63);i+=1;ensure!(v==0||v>=128,"overlong UTF-8");v}
            else if a&0xf0==0xe0 {ensure!(i+1<raw.len()&&raw[i]&0xc0==0x80&&raw[i+1]&0xc0==0x80,"invalid modified UTF-8");let v=(u16::from(a&15)<<12)|(u16::from(raw[i]&63)<<6)|u16::from(raw[i+1]&63);i+=2;ensure!(v>=2048,"overlong UTF-8");v}
            else {bail!("invalid modified UTF-8")};units.push(unit);
        }
        String::from_utf16(&units).context("invalid ABX UTF-16")
    }
    fn intern(&mut self)->Result<String>{let id=self.num(2)? as usize;if id==65535{let s=self.utf()?;if self.strings.len()<65535{self.strings.push(s.clone());}Ok(s)}else{self.strings.get(id).cloned().context("invalid ABX string reference")}}
    fn value(&mut self,kind:u8)->Result<String>{Ok(match kind {
        0x10=>String::new(),0x20=>self.utf()?,0x30=>self.intern()?,
        0x60=>(self.num(4)? as u32 as i32).to_string(),0x70=>format!("0x{:x}",self.num(4)?),
        0x80=>(self.num(8)? as i64).to_string(),0x90=>format!("0x{:x}",self.num(8)?),
        0xa0=>f32::from_bits(self.num(4)? as u32).to_string(),0xb0=>f64::from_bits(self.num(8)?).to_string(),
        0xc0=>"true".into(),0xd0=>"false".into(),
        0x40|0x50=>{let n=self.num(2)? as usize;let raw=self.bytes(n)?;raw.iter().map(|b|format!("{b:02x}")).collect()},
        _=>bail!("unsupported ABX value type")
    })}
}
fn escape(s:&str)->String{quick_xml::escape::escape(s).into_owned()}
fn name(s:&str)->Result<()> {ensure!(!s.is_empty()&&s.bytes().all(|c|c.is_ascii_alphanumeric()||matches!(c,b'_'|b'-'|b':'|b'.')),"invalid ABX XML name");Ok(())}
pub fn decode(data:&[u8])->Result<Vec<u8>>{
    ensure!(data.starts_with(b"ABX\0")&&data.len()<=16*1024*1024,"invalid ABX header or size");
    let mut d=Decoder{input:Cursor::new(&data[4..]),strings:Vec::new()};let mut xml=String::new();let mut stack=Vec::new();let mut pending=false;let mut roots=0;
    for _ in 0..500_000 {
        let token=d.num(1)? as u8;let event=token&15;let kind=token&240;
        if event!=15&&pending{xml.push('>');pending=false;}
        match event {
            0=>ensure!(xml.is_empty(),"late ABX start"),
            1=>{ensure!(stack.is_empty()&&roots==1&&d.input.position() as usize==data.len()-4,"invalid ABX document end");return Ok(xml.into_bytes());},
            2=>{let tag=d.intern()?;name(&tag)?;ensure!(stack.len()<128,"ABX nesting too deep");if stack.is_empty(){roots+=1;ensure!(roots==1,"multiple roots");}xml.push('<');xml.push_str(&tag);stack.push(tag);pending=true;},
            3=>{let tag=d.intern()?;ensure!(stack.pop().as_deref()==Some(tag.as_str()),"unbalanced ABX tags");xml.push_str("</");xml.push_str(&tag);xml.push('>');},
            15=>{ensure!(pending,"attribute outside start tag");let key=d.intern()?;name(&key)?;let value=d.value(kind)?;xml.push(' ');xml.push_str(&key);xml.push_str("=\"");xml.push_str(&escape(&value));xml.push('"');},
            4..=9=>{let text=d.value(kind)?;if matches!(event,4|5|7){xml.push_str(&escape(&text));}},
            _=>bail!("unsupported ABX event")
        }
        ensure!(xml.len()<=32*1024*1024,"expanded ABX too large");
    }
    bail!("too many ABX events")
}
#[cfg(test)]
mod tests {
    use super::*;
    fn intern(s:&str)->Vec<u8>{let mut b=vec![255,255];b.extend_from_slice(&(s.len() as u16).to_be_bytes());b.extend_from_slice(s.as_bytes());b}
    #[test]fn typed_flags_and_references(){let mut b=b"ABX\0\x10\x32".to_vec();b.extend(intern("packages"));b.push(0x32);b.extend(intern("package"));b.push(0x2f);b.extend(intern("name"));b.extend_from_slice(&[0,8]);b.extend_from_slice(b"com.test");b.push(0x6f);b.extend(intern("publicFlags"));b.extend_from_slice(&128u32.to_be_bytes());b.extend_from_slice(&[0x33,0,1,0x33,0,0,0x11]);let rows=crate::parse(&b).unwrap();assert_eq!(rows[0].category,crate::Category::System);}
    #[test]fn rejects_truncated_and_bad_pool(){for b in [b"ABX\0".as_slice(),b"ABX\0\x32\0\x01",b"ABX\0\x32\xff\xff\0\x05a"]{assert!(decode(b).is_err());}}
}