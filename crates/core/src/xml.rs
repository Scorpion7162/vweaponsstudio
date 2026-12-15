use anyhow::{Result, bail, ensure};
use quick_xml::{
    Reader, Writer,
    events::{BytesEnd, BytesStart, BytesText, Event},
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Node {
    pub tag: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attributes: Vec<(String, String)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<Node>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
}

impl Node {
    pub fn new(tag: &str) -> Self {
        Self {
            tag: tag.into(),
            attributes: vec![],
            children: vec![],
            text: String::new(),
        }
    }

    pub fn child(&self, tag: &str) -> Option<&Self> {
        self.children.iter().find(|child| child.tag == tag)
    }

    pub fn field(&self, tag: &str) -> &str {
        self.child(tag).map_or("", |child| child.text.as_str())
    }

    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    pub fn parse(xml: &str) -> Result<Self> {
        // The reference exporter labels its UTF-8 output "UTF - 8".
        let mut reader = Reader::from_str(xml.trim_start_matches('\u{feff}'));
        let mut stack: Vec<Self> = Vec::new();
        let mut document = Self::new("");
        loop {
            let event = reader.read_event()?;
            match event {
                Event::Start(ref start) | Event::Empty(ref start) => {
                    let mut node = Self::new(std::str::from_utf8(start.name().as_ref())?);
                    for attr in start.attributes() {
                        let attr = attr?;
                        node.attributes.push((
                            std::str::from_utf8(attr.key.as_ref())?.into(),
                            attr.normalized_value(quick_xml::XmlVersion::Implicit1_0)?
                                .into_owned(),
                        ));
                    }
                    if matches!(event, Event::Start(_)) {
                        anyhow::ensure!(stack.len() < 96, "XML nesting exceeds 96 levels");
                        stack.push(node);
                    } else {
                        stack
                            .last_mut()
                            .unwrap_or(&mut document)
                            .children
                            .push(node);
                    }
                }
                Event::End(_) => {
                    let mut node = stack
                        .pop()
                        .ok_or_else(|| anyhow::anyhow!("Unexpected closing tag"))?;
                    node.normalize_text()?;
                    stack
                        .last_mut()
                        .unwrap_or(&mut document)
                        .children
                        .push(node);
                }
                Event::Text(value) => stack
                    .last_mut()
                    .unwrap_or(&mut document)
                    .text
                    .push_str(&value.decode()?),
                Event::CData(value) => stack
                    .last_mut()
                    .unwrap_or(&mut document)
                    .text
                    .push_str(&value.decode()?),
                Event::GeneralRef(value) => {
                    let decoded = value.decode()?;
                    let escaped = format!("&{decoded};");
                    stack
                        .last_mut()
                        .unwrap_or(&mut document)
                        .text
                        .push_str(&quick_xml::escape::unescape(&escaped)?);
                }
                Event::DocType(_) => bail!("DOCTYPE is unsupported in GTA metadata"),
                Event::Eof => break,
                _ => {}
            }
        }
        ensure!(
            stack.is_empty() && document.children.len() == 1 && document.text.trim().is_empty(),
            "Expected one complete XML root"
        );
        Ok(document.children.pop().unwrap())
    }

    fn normalize_text(&mut self) -> Result<()> {
        let trimmed = self.text.trim();
        if trimmed.len() != self.text.len() {
            self.text = trimmed.to_owned();
        }
        ensure!(
            self.children.is_empty() || self.text.is_empty(),
            "Mixed XML content in {}",
            self.tag
        );
        Ok(())
    }

    pub fn xml(&self) -> Result<String> {
        self.xml_with_entries(None, &[])
    }

    pub(crate) fn xml_with_entries(
        &self,
        parent: Option<&Node>,
        entries: &[&Node],
    ) -> Result<String> {
        let mut writer = Writer::new_with_indent(Vec::new(), b' ', 2);
        writer.write_event(Event::Decl(quick_xml::events::BytesDecl::new(
            "1.0",
            Some("UTF-8"),
            None,
        )))?;
        let mut start = BytesStart::new(String::with_capacity(128));
        self.write(&mut writer, &mut start, parent, entries)?;
        let mut bytes = writer.into_inner();
        bytes.push(b'\n');
        Ok(String::from_utf8(bytes)?)
    }

    fn write(
        &self,
        writer: &mut Writer<Vec<u8>>,
        scratch: &mut BytesStart<'_>,
        parent: Option<&Node>,
        entries: &[&Node],
    ) -> Result<()> {
        let start = if self.attributes.is_empty() {
            BytesStart::new(&self.tag)
        } else {
            scratch.clear_attributes().set_name(self.tag.as_bytes());
            for (key, value) in &self.attributes {
                scratch.push_attribute((key.as_str(), value.as_str()));
            }
            scratch.borrow()
        };
        let additional = if parent.is_some_and(|node| std::ptr::eq(node, self)) {
            entries
        } else {
            &[]
        };
        if self.children.is_empty() && self.text.is_empty() && additional.is_empty() {
            writer.write_event(Event::Empty(start))?;
        } else {
            writer.write_event(Event::Start(start))?;
            if !self.text.is_empty() {
                writer.write_event(Event::Text(BytesText::new(&self.text)))?;
            }
            for child in &self.children {
                child.write(writer, scratch, parent, entries)?;
            }
            for child in additional {
                child.write(writer, scratch, None, &[])?;
            }
            writer.write_event(Event::End(BytesEnd::new(&self.tag)))?;
        }
        Ok(())
    }
}
