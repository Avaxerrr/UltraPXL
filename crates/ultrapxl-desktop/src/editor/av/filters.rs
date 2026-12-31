use super::{Edits, Output, plan::Plan};
use std::process::Command;

// The same spatial filters drive the still preview, playable sample and export.
pub(super) fn spatial(e: &Edits, o: &Output, limit: Option<u32>) -> Vec<String> {
    let mut vf = vec![];
    if let Some([x, y, w, h]) = e.crop {
        vf.push(format!("crop=w={w}:h={h}:x={x}:y={y}:exact=1"));
    }
    match e.turns % 4 {
        1 => vf.push("transpose=clock".into()),
        2 => vf.extend(["hflip".into(), "vflip".into()]),
        3 => vf.push("transpose=cclock".into()),
        _ => {}
    }
    if e.flip_x {
        vf.push("hflip".into())
    }
    if e.flip_y {
        vf.push("vflip".into())
    }
    if e.brightness != 0 || e.contrast != 0 || e.saturation != 0 {
        let b = f64::from(e.brightness) / 100.;
        let c = 1. + f64::from(e.contrast) / 100.;
        let s = 1. + f64::from(e.saturation) / 100.;
        // lutyuv works at the source precision on 8/10/12/16-bit video.
        vf.push(format!("lutyuv=y='clip((val-maxval/2)*{c}+maxval*(0.5+{b}),0,maxval)':u='(val-((minval+maxval)/2))*{s}+((minval+maxval)/2)':v='(val-((minval+maxval)/2))*{s}+((minval+maxval)/2)'"));
    }
    let (mut width, mut height) = (e.width, e.height);
    if let Some(max) = limit
        && width.max(height) > max
    {
        let ratio = f64::from(max) / f64::from(width.max(height));
        width = (f64::from(width) * ratio).round() as u32;
        height = (f64::from(height) * ratio).round() as u32;
    }
    if width > 0 || height > 0 {
        let flags = match o.resize.as_str() {
            "linear" => "bilinear",
            "cubic" => "bicubic",
            "nearest" => "neighbor",
            _ => "lanczos",
        };
        let dim = |v: u32| if v == 0 { -2 } else { v as i64 };
        vf.push(format!(
            "scale={}:{}:flags={flags},setsar=1",
            dim(width),
            dim(height)
        ));
    }
    vf
}

// Work in linear RGB before compressing highlights. Keep the intermediate
// at high precision until FFmpeg converts to the encoder or preview format.
pub(super) const TO_SDR: &str = concat!(
    // Exact crops and aspect-fit previews may have odd dimensions.
    "format=yuv444p16le,zscale=t=linear:npl=100,format=gbrpf32le,zscale=p=bt709,",
    "tonemap=tonemap=mobius:desat=2:peak=10,",
    "zscale=t=bt709:m=bt709:r=limited:dither=error_diffusion,format=yuv444p16le"
);

fn video(p: &Plan) -> Vec<String> {
    let mut vf = spatial(p.e, p.o, p.sample.then_some(960));
    if p.speed != 1. {
        vf.push(format!("settb=AVTB,setpts=PTS/{:.6}", p.speed))
    }
    if p.o.fps > 0. {
        vf.push(format!("fps={:.6}", p.o.fps))
    }
    if p.sample {
        vf.push(
            "scale=w='min(960,iw)':h='min(540,ih)':force_original_aspect_ratio=decrease".into(),
        );
    }
    if matches!(p.video, Some("h264" | "hevc" | "av1" | "vp9" | "prores")) {
        vf.push("pad=ceil(iw/2)*2:ceil(ih/2)*2".into())
    }
    if p.s.color.transfer().is_some() && p.video.is_some_and(|v| v != "copy") {
        if p.o.tone_map {
            vf.push(TO_SDR.into());
        }
        // Per-frame enhancements and original peak levels no longer describe
        // edited pixels. Do not attach them to the new picture.
        for data in [
            "DOVI_RPU_BUFFER",
            "DOVI_METADATA",
            "DYNAMIC_HDR_PLUS",
            "DYNAMIC_HDR_VIVID",
            "CONTENT_LIGHT_LEVEL",
            "AMBIENT_VIEWING_ENVIRONMENT",
        ] {
            vf.push(format!("sidedata=mode=delete:type={data}"));
        }
        if p.o.tone_map {
            vf.push("sidedata=mode=delete:type=MASTERING_DISPLAY_METADATA".into());
        }
    }
    vf
}

fn audio(p: &Plan) -> Vec<String> {
    let (e, o) = (p.e, p.o);
    let mut af = vec![];
    if p.speed != 1. {
        // Avoid skipped samples above 2x and support rates below 0.5x.
        let rate = p.speed.sqrt();
        af.push(format!("atempo={rate},atempo={rate}"));
    }
    if e.normalize {
        let rate = if o.sample_rate != 0 {
            o.sample_rate
        } else {
            p.s.rate
        };
        af.push("loudnorm=I=-16:TP=-1.5:LRA=11".into());
        if rate > 0 {
            af.push(format!("aresample={rate}"))
        }
    }
    if e.gain != 0. {
        af.push(format!("volume={:.4}dB", e.gain))
    }
    if e.fade_in > p.offset {
        af.push(format!(
            "afade=t=in:d={:.6}:silence={:.8}",
            e.fade_in - p.offset,
            p.offset / e.fade_in
        ));
    }
    if e.fade_out > 0. && p.total > p.offset {
        let fade = e.fade_out.min(p.total);
        let left = p.total - p.offset;
        if left < fade {
            af.push(format!("volume={:.8}", left / fade))
        }
        af.push(format!(
            "afade=t=out:st={:.6}:d={:.6}",
            (left - fade).max(0.),
            left.min(fade)
        ));
    }
    if o.limiter {
        af.push("alimiter=limit=0.98:level=0:latency=1".into())
    }
    if e.normalize && p.audio == Some("flac") {
        // The final loudnorm batch can exceed a FLAC frame's sample limit.
        af.push("asetnsamples=n=4096:p=0".into())
    }
    af
}

pub(super) fn map(c: &mut Command, p: &Plan) {
    let v = p.video.is_some();
    let a = p.audio.is_some();
    let vf = video(p).join(",");
    let af = audio(p).join(",");
    if p.spans.len() == 2 {
        // Independent seeks skip the removed range, even on long recordings.
        // Use a joint concat so both clocks advance at the same boundary.
        let mut graph = String::new();
        for i in 0..2 {
            if v {
                graph.push_str(&format!("[{i}:V:0]"))
            }
            if a {
                graph.push_str(&format!("[{i}:a:0]"))
            }
        }
        graph.push_str(&format!("concat=n=2:v={}:a={}", v as u8, a as u8));
        if v {
            graph.push_str("[v]")
        }
        if a {
            graph.push_str("[a]")
        }
        for (enable, id, filter) in [(v, "v", vf), (a, "a", af)] {
            if enable {
                let name = if filter.is_empty() {
                    format!("[{id}]")
                } else {
                    graph.push_str(&format!(";[{id}]{filter}[{id}out]"));
                    format!("[{id}out]")
                };
                c.args(["-map", &name]);
            }
        }
        c.args(["-filter_complex", &graph]);
    } else {
        if v {
            c.args(["-map", "0:V:0"]);
            if p.video != Some("copy") && !vf.is_empty() {
                c.args(["-vf", &vf]);
            }
        }
        if a {
            c.args(["-map", if p.all_audio { "0:a" } else { "0:a:0" }]);
            if p.audio != Some("copy") && !af.is_empty() {
                c.args(["-af", &af]);
            }
        }
    }
    for i in &p.subs {
        c.args(["-map", &format!("0:{i}"), "-c:s", "copy"]);
    }
    if p.cover
        && let Some(track) = if p.e.artwork.is_some() {
            Some(format!("{}:v:0", p.spans.len()))
        } else {
            p.s.cover.map(|i| format!("0:{i}"))
        }
    {
        c.args([
            "-map",
            &track,
            "-c:v",
            "copy",
            "-disposition:v:0",
            "attached_pic",
        ]);
    }
}
