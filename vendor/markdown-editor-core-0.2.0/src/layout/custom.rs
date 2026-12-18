//! Code blocks drawn by a [`BlockRenderer`](crate::BlockRenderer).
//!
//! The block gets the measured area and one empty line for the caret and
//! hit-testing; the widget shows the code again when the caret enters it.

use super::{Decor, DiagramHit, FormulaHit, Line, Pass, metrics};
use crate::doc::TextAlign;
use crate::geometry::Size;

impl Pass<'_> {
    /// The rendered block `index` of `size`, at `left`, measured for `available`.
    pub fn custom(&mut self, index: usize, indent: &[f32], left: f32, available: Size, size: Size) {
        let block = &self.doc.blocks[index];
        let m = metrics(block.leaf, self.style, self.z);
        let w = size.width.clamp(1.0, available.width.max(1.0));
        let h = size.height.max(m.line_height);
        let is_formula = block.is_formula_block();
        let is_mermaid = block.is_mermaid_block();
        // Rendered formulas and Mermaid diagrams default to centred and can
        // be aligned left / centre / right like a paragraph block.
        let x = if is_formula || is_mermaid {
            let extra = (available.width - w).max(0.0);
            match block.align {
                TextAlign::Center => left + extra / 2.0,
                TextAlign::Right => left + extra,
                _ => left,
            }
        } else {
            left
        };

        self.flow.fit(h);
        let top = self.flow.y;
        self.quote_bars(block, indent, true, top, top + h);
        self.markers(index, indent, &m, top);
        self.layout.decor.push(Decor::Custom {
            block: index,
            x,
            y: top,
            w,
            h,
            available,
        });
        if is_formula {
            let tex: String = block.chars.iter().collect::<String>().trim().to_string();
            self.layout.formulas.push(FormulaHit {
                block: index,
                start: 0,
                end: block.chars.len(),
                x,
                y: top,
                w,
                h,
                display: true,
                tex,
            });
        }
        if is_mermaid {
            self.layout.diagrams.push(DiagramHit {
                block: index,
                x,
                y: top,
                w,
                h,
                code: block.text(),
            });
        }
        self.layout.lines.push(Line {
            block: index,
            start: 0,
            end: 0,
            xs: vec![x],
            y: top,
            height: h,
            size: m.size,
            color: m.color,
            last: true,
            page: self.flow.page,
            images: Vec::new(),
            cell: None,
        });
        self.flow.y = top + h;
    }
}
