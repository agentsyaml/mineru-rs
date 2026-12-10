use super::stage::{OfficialOutputStage, check_stage_deadline};
use super::validate::io;
use crate::{VlmError, VlmResult};
use std::io::{self as stdio, Read, Seek, SeekFrom, Write};

impl OfficialOutputStage {
    pub(super) fn write_final_outputs(&mut self, deadline: std::time::Instant) -> VlmResult<()> {
        let mut middle = self
            .stage()?
            .create(format!("{}_middle.json", self.stem))
            .map_err(io)?;
        self.write_fragment(&mut middle, b"{\"pdf_info\":[")?;
        for (position, page) in self.pages.clone().into_iter().enumerate() {
            check_stage_deadline(deadline)?;
            if position != 0 {
                self.write_fragment(&mut middle, b",")?;
            }
            self.append_part(&mut middle, format!("{page:020}-middle.json"))?;
        }
        self.write_fragment(
            &mut middle,
            b"],\"_backend\":\"vlm\",\"_version_name\":\"3.4.5\"}",
        )?;

        let mut model = self
            .stage()?
            .create(format!("{}_model.json", self.stem))
            .map_err(io)?;
        self.write_fragment(&mut model, b"[")?;
        for (position, page) in self.pages.clone().into_iter().enumerate() {
            check_stage_deadline(deadline)?;
            if position != 0 {
                self.write_fragment(&mut model, b",")?;
            }
            self.append_part(&mut model, format!("{page:020}-model.json"))?;
        }
        self.write_fragment(&mut model, b"]")?;

        let mut content = self
            .stage()?
            .create(format!("{}_content_list.json", self.stem))
            .map_err(io)?;
        self.write_fragment(&mut content, b"[")?;
        let mut content_written = false;
        for page in self.pages.clone() {
            check_stage_deadline(deadline)?;
            let mut source = self
                .parts()?
                .open(format!("{page:020}-content.json"))
                .map_err(io)?;
            let length =
                usize::try_from(source.metadata().map_err(io)?.len()).unwrap_or(usize::MAX);
            if length < 2 {
                return Err(VlmError::Protocol {
                    operation: "official output staging",
                    message: "page content output is not an array".into(),
                });
            }
            let mut first = [0; 1];
            let mut last = [0; 1];
            source.read_exact(&mut first).map_err(io)?;
            source.seek(SeekFrom::End(-1)).map_err(io)?;
            source.read_exact(&mut last).map_err(io)?;
            let inner = length - 2;
            if first != *b"[" || last != *b"]" {
                return Err(VlmError::Protocol {
                    operation: "official output staging",
                    message: "page content output is not an array".into(),
                });
            }
            if inner != 0 {
                if content_written {
                    self.write_fragment(&mut content, b",")?;
                }
                self.charge_text(inner as u64)?;
                source.seek(SeekFrom::Start(1)).map_err(io)?;
                stdio::copy(&mut source.take(inner as u64), &mut content).map_err(io)?;
                content_written = true;
            }
        }
        self.write_fragment(&mut content, b"]")?;

        let mut v2 = self
            .stage()?
            .create(format!("{}_content_list_v2.json", self.stem))
            .map_err(io)?;
        self.write_fragment(&mut v2, b"[")?;
        for (position, page) in self.pages.clone().into_iter().enumerate() {
            check_stage_deadline(deadline)?;
            if position != 0 {
                self.write_fragment(&mut v2, b",")?;
            }
            self.append_part(&mut v2, format!("{page:020}-v2.json"))?;
        }
        self.write_fragment(&mut v2, b"]")?;

        let mut markdown = self
            .stage()?
            .create(format!("{}.md", self.stem))
            .map_err(io)?;
        let mut markdown_written = false;
        for page in self.pages.clone() {
            check_stage_deadline(deadline)?;
            let name = format!("{page:020}-markdown.md");
            let bytes = usize::try_from(self.parts()?.metadata(&name).map_err(io)?.len())
                .unwrap_or(usize::MAX);
            if bytes == 0 {
                continue;
            }
            if markdown_written {
                self.write_fragment(&mut markdown, b"\n\n")?;
            }
            self.charge_text(bytes as u64)?;
            stdio::copy(&mut self.parts()?.open(name).map_err(io)?, &mut markdown).map_err(io)?;
            markdown_written = true;
        }
        Ok(())
    }

    fn write_fragment<W: Write>(&mut self, output: &mut W, bytes: &[u8]) -> VlmResult<()> {
        self.charge_text(bytes.len() as u64)?;
        output.write_all(bytes).map_err(io)
    }
}
impl Drop for OfficialOutputStage {
    fn drop(&mut self) {
        self.close_stage_handles();
        drop(self.staging_parent.take());
        if let Some(cleanup) = self.cleanup.take() {
            cleanup.detach(false);
        }
    }
}
