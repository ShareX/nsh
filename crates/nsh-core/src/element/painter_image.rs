//! `Painter` drawing an in-memory [`ImageSrc`] (FORK PATCH: #4).

use super::{ImageSrc, host::Painter};
use crate::{
    canvas::{CanvasImage, CanvasOp, Num},
    geometry::{Bounds, Points, ScaledPixels},
};

impl Painter {
    /// Draws the image `src` names into `dest`: what [`Self::draw_image`]
    /// does for a URL, and the way to draw a pixel buffer
    /// ([`ImageSrc::rgba`]) the app renders itself. The buffer is uploaded
    /// once and kept by its key for as long as a drawing names it, so
    /// recording the same `src` into every frame's drawing costs no new
    /// upload.
    pub fn draw_image_src(self, src: &ImageSrc, dest: Bounds<Points>) -> Self {
        self.draw_image_part_src(src, None, dest)
    }

    /// Draws the part `source` of the image `src` names (in the image's
    /// pixels; `None`: all of it) into `dest`: a dirty rectangle of a
    /// buffer kept from an earlier frame, or a zoomed crop of it.
    pub fn draw_image_part_src(
        self,
        src: &ImageSrc,
        source: Option<Bounds<ScaledPixels>>,
        dest: Bounds<Points>,
    ) -> Self {
        self.op(CanvasOp::DrawImage {
            image: CanvasImage {
                uri: src.uri.to_arc(),
                data: src.data.clone(),
            },
            source,
            dest: [
                dest.origin.x,
                dest.origin.y,
                dest.size.width,
                dest.size.height,
            ]
            .map(|v| Num::Const(v.0)),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{bounds, point, px, size};

    fn dest() -> Bounds<Points> {
        bounds(point(px(0.0), px(0.0)), size(px(8.0), px(4.0)))
    }

    fn drawn(painter: Painter) -> CanvasImage {
        painter
            .finish()
            .images()
            .next()
            .expect("an image is recorded")
            .clone()
    }

    #[test]
    fn a_drawn_pixel_buffer_carries_its_pixels_under_its_key() {
        let src = ImageSrc::rgba(2, 1, vec![1, 2, 3, 4, 5, 6, 7, 8]);
        let image = drawn(Painter::new().draw_image_src(&src, dest()));
        assert!(image.uri.starts_with("data:image/png;nsh-key="));
        let data = image.data.expect("the buffer travels with the op");
        assert_eq!(data.rgba(), Some((2, 1, &[1u8, 2, 3, 4, 5, 6, 7, 8][..])));
    }

    #[test]
    fn the_same_source_has_the_same_key_every_frame() {
        let src = ImageSrc::rgba(1, 1, vec![9, 9, 9, 255]);
        let a = drawn(Painter::new().draw_image_src(&src, dest()));
        let b = drawn(Painter::new().draw_image_part_src(
            &src,
            Some(bounds(
                point(
                    crate::geometry::ScaledPixels(0.0),
                    crate::geometry::ScaledPixels(0.0),
                ),
                size(
                    crate::geometry::ScaledPixels(1.0),
                    crate::geometry::ScaledPixels(1.0),
                ),
            )),
            dest(),
        ));
        assert_eq!(a.uri, b.uri);
        // One buffer, shared: nothing is copied per frame.
        assert_eq!(a.data, b.data);
        // Another buffer is another image.
        let other = ImageSrc::rgba(1, 1, vec![9, 9, 9, 255]);
        assert_ne!(
            a.uri,
            drawn(Painter::new().draw_image_src(&other, dest())).uri
        );
    }

    #[test]
    fn a_plain_source_draws_as_its_uri_does() {
        let image = drawn(Painter::new().draw_image_src(&ImageSrc::from("asset:/a.png"), dest()));
        assert_eq!(&*image.uri, "asset:/a.png");
        assert!(image.data.is_none());
    }
}
