//! Materials of the game: their settings, and what the viewer has to know of them.
use crate::files::{GameFiles, block};
use crate::kv3;
use serde_json::{Map, Value, json};
use std::collections::HashMap;

/// Everything a compiled material says, by name.
#[derive(Clone, Debug, Default)]
pub struct Material { pub name: String, pub shader: String, ints: HashMap<String, f64>, floats: HashMap<String, f64>, vectors: HashMap<String, Vec<f64>>, textures: HashMap<String, String>, texts: HashMap<String, String>, numbers: HashMap<String, f64> }

/// The shortest way to write a 32 bit number that still means the same.
pub fn tidy(x: f64) -> f64 { if x.abs() < 1e7 { format!("{}", x as f32).parse().unwrap_or(x) } else { x } }
pub fn linear(x: f64) -> f64 { if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) } }
fn base(f: &str) -> &str { f.rsplit('/').next().unwrap_or(f) }

impl Material {
    pub fn read(files: &GameFiles, path: &str) -> Option<Material> {
        let b = files.read(&format!("{path}_c"))?;
        let d = kv3::parse(block(&b, b"DATA")?).ok()?;
        let all = |k: &str| d[k].list().iter().map(|x| (x["m_name"].text().to_string(), x));
        Some(Material {
            name: base(path).trim_end_matches(".vmat").into(), shader: d["m_shaderName"].text().trim_end_matches(".vfx").into(),
            ints: all("m_intParams").map(|(k, x)| (k, x["m_nValue"].number().unwrap_or(0.0))).collect(), floats: all("m_floatParams").map(|(k, x)| (k, tidy(x["m_flValue"].number().unwrap_or(0.0)))).collect(),
            vectors: all("m_vectorParams").map(|(k, x)| (k, x["m_value"].list().iter().map(|v| tidy(v.number().unwrap_or(0.0))).collect())).collect(), textures: all("m_textureParams").map(|(k, x)| (k, x["m_pValue"].text().to_string())).filter(|x| !x.1.is_empty()).collect(),
            numbers: all("m_intAttributes").map(|(k, x)| (k, x["m_nValue"].number().unwrap_or(0.0))).chain(all("m_floatAttributes").map(|(k, x)| (k, tidy(x["m_flValue"].number().unwrap_or(0.0))))).collect(),
            texts: all("m_stringAttributes").map(|(k, x)| (k, [&x["m_value"], &x["m_pValue"], &x["m_szValue"]].iter().find_map(|v| Some(v.text()).filter(|t| !t.is_empty())).unwrap_or("").to_string())).collect(),
        })
    }
    pub fn int(&self, k: &str) -> Option<f64> { self.ints.get(k).copied() }
    pub fn on(&self, k: &str) -> bool { self.int(k).unwrap_or(0.0) != 0.0 }
    pub fn float(&self, k: &str) -> Option<f64> { self.floats.get(k).copied() }
    pub fn vector(&self, k: &str) -> Option<&Vec<f64>> { self.vectors.get(k) }
    pub fn texture(&self, k: &str) -> Option<&str> { self.textures.get(k).map(String::as_str) }
    pub fn first(&self, l: &[&str]) -> Option<&str> { l.iter().find_map(|k| self.texture(k)) }
    /// What it is made of: how it sounds and breaks.
    pub fn surface(&self) -> Option<String> { self.texts.get("PhysicsSurfaceProperties").filter(|s| !s.is_empty()).map(|s| s.to_lowercase()) }
    pub fn textures(&self) -> impl Iterator<Item = (&String, &String)> { self.textures.iter() }
    /// Something its author noted about it that is not for the shader.
    pub fn number(&self, k: &str) -> Option<f64> { self.numbers.get(k).copied().or_else(|| self.texts.get(k)?.parse().ok()) }
    pub fn attribute(&self, k: &str) -> Option<&str> { self.texts.get(k).map(String::as_str).filter(|s| !s.is_empty()) }
    pub fn all_textures(&self) -> impl Iterator<Item = &String> { self.textures.values() }
    /// All settings but those named Texture: colours that pictures were made from, of no use any more.
    pub fn params(&self) -> Map<String, Value> { let mut m = Map::new(); for (k, v) in self.ints.iter().chain(&self.floats) { m.insert(k.clone(), json!(v)); } for (k, v) in &self.vectors { if !k.starts_with("Texture") { m.insert(k.clone(), json!(v)); } } m }
}

/// A material as the viewer wants it. Pictures are named by file and by the slot they were in; they get their numbers later.
pub struct Plan { pub d: Map<String, Value>, pub tex: Vec<(&'static str, String, &'static str)> }

fn four(v: &[f64], more: &[f64]) -> Value { json!(v.iter().chain(more).copied().collect::<Vec<_>>()) }

/// Settings of one layer of the shader that newer maps are built with.
fn layer(m: &Material, n: usize) -> Value {
    let f = |k: &str, d: f64| m.float(&format!("{k}{n}")).unwrap_or(d); let i = |k: &str, d: f64| m.int(&format!("{k}{n}")).unwrap_or(d);
    let v = |k: &str, d: &[f64]| m.vector(&format!("{k}{n}")).cloned().unwrap_or_else(|| d.to_vec());
    let (a, s, o) = (v("g_vAmbientOcclusionLevels", &[0.0, 0.5, 1.0]), v("g_vTexCoordScale", &[1.0, 1.0]), v("g_vTexCoordOffset", &[0.0, 0.0]));
    let mut d = json!({
        "color": [f("g_fTextureColorContrast", 1.0), f("g_fTextureColorSaturation", 1.0), f("g_fTextureColorBrightness", 1.0)], "all": (i("g_nColorCorrectionMode", 0.0) == 1.0) as i32, "tint": v("g_vTextureColorTint", &[1.0; 3])[..3],
        "rough": [f("g_fTextureRoughnessContrast", 1.0), f("g_fTextureRoughnessBrightness", 1.0)], "mask": [f("g_fTintMaskContrast", 1.0), f("g_fTintMaskBrightness", 1.0)],
        "ao": [-a[0], 2.0 - a[2], -1.4427 * (1.0 - a[1]).max(1e-4).ln()], "bump": f("g_fTextureNormalContrast", 1.0), "height": [f("g_flHeightMapScale", 1.0), f("g_flHeightMapZeroPoint", 0.5)],
        "model": i("g_bModelTint", 1.0), "paint": i("g_nVertexColorMode", 0.0), "metal": i("g_bMetalness", 1.0), "uv": [s[0], s[1], o[0], o[1]], "second": (i("g_nUVSet", 1.0) == 2.0) as i32,
    });
    if n == 1 { return d; }
    // How it lies on the layers below, and what happens along its edge.
    d["lay"] = json!([
        [f("g_flBlendSoftness", 0.01), f("g_flUnderlyingHeightMapInfluence", 1.0), f("g_flMaskWithHeight", 0.0), f("g_flColorReplace", 1.0)], [f("g_flColorOverlay", 0.0), f("g_flNormalReplace", 1.0), f("g_flNormalCombine", 0.0), f("g_flAOReplace", 1.0)],
        [f("g_flAOCombine", 0.0), f("g_flRoughnessReplace", 1.0), f("g_flRoughnessCombine", 0.0), f("g_flMetalnessReplace", 1.0)], [i("F_BLEND_BY_FACING_DIRECTION_", 0.0), f("g_flFacingDirectionMaskSpread", 0.5), f("g_vFacingDirectionMaskSoftness", 0.5), f("g_vFacingDirectionMaskNormalMapStrength", 1.0)],
    ]);
    if i("F_BLEND_EFFECTS_", 0.0) != 0.0 {
        let k = v("g_vBorderLayerAmount", &[1.0, 1.0]);
        d["border"] = json!({ "tint": v("g_vBorderTint", &[1.0; 3])[..3].iter().map(|x| linear(*x)).collect::<Vec<_>>(), "at": [f("g_flBorderOffset", 0.0), f("g_flBorderSpread", 0.0), f("g_flBorderSoftness", 0.0), i("F_BORDER_BLEND_MODE_", 0.0)], "by": [i("g_bBorderTintMask", 1.0), k[0], k[1], if i("F_BORDER_ROUGHNESS_", 0.0) != 0.0 { f("g_fBorderRoughness", 1.0) } else { -1.0 }] });
    }
    d
}

/// `tint` is what the object and the mesh are coloured with, already linear.
pub fn describe(m: &Material, tint: [f64; 3]) -> Plan {
    let (i, f) = (|k: &str| m.int(k), |k: &str, d: f64| m.float(k).unwrap_or(d));
    let on = |k: &str| m.on(k); let v = |k: &str| m.vector(k); let t = |k: &str| m.texture(k).map(String::from);
    let lin = |c: &[f64]| c.iter().take(3).map(|x| linear(*x)).collect::<Vec<_>>();
    let or = |k: &str, d: &[f64]| v(k).cloned().unwrap_or_else(|| d.to_vec()); let two = |k: &str, d: [f64; 2]| { let c = or(k, &d); [c[0], c[1]] };
    let sh = m.shader.as_str(); let has = |l: &[&str]| l.iter().any(|x| sh.contains(x));
    // How much of an object's own colour a material takes on is up to the material. The layered shader works that out itself.
    let much = if has(&["csgo_environment"]) { 1.0 } else { f("g_flModelTintAmount", 1.0) };
    let own = or("g_vColorTint", &[1.0; 3]); let mut paint: Vec<f64> = (0..3).map(|k| tidy((1.0 + (tint[k] - 1.0) * much) * linear(own[k]))).collect();
    let mode = i("F_BLEND_MODE");
    let mut d = Map::new(); let mut tex: Vec<(&'static str, String, &'static str)> = vec![];
    let set = |tex: &mut Vec<(&'static str, String, &'static str)>, k: &'static str, x: Option<String>, slot: &'static str| { tex.retain(|e| e.0 != k); if let Some(x) = x { tex.push((k, x, slot)); } };
    let (masked, seen_through) = (on("F_ALPHA_TEST"), on("F_TRANSLUCENT") || mode.is_some_and(|x| x != 0.0 && x != 2.0) || has(&["csgo_glass", "csgo_effects", "water_fancy"]));
    let mut blend = "opaque";
    d.insert("name".into(), json!(m.name)); d.insert("shader".into(), json!(sh)); d.insert("flags".into(), json!({}));
    if on("F_RENDER_BACKFACES") { d.insert("two".into(), json!(1)); }
    if masked { blend = "mask"; d.insert("cut".into(), json!(f("g_flAlphaTestReference", 0.5))); } else if seen_through { blend = "blend"; }
    if mode == Some(2.0) { blend = "mask"; d.insert("cut".into(), json!(f("g_flAlphaTestReference", 0.5))); }
    if mode == Some(3.0) { blend = "mod2x"; }
    if mode == Some(4.0) || on("F_ADDITIVE_BLEND") { blend = "add"; }
    if has(&["overlay", "decal"]) || on("F_OVERLAY") || on("F_DEPTH_BIAS") { d.insert("overlay".into(), json!(1)); }
    if has(&["unlit", "effects"]) { d.insert("unlit".into(), json!(1)); }
    if has(&["black_unlit"]) { paint = vec![0.0; 3]; }
    let done = |mut d: Map<String, Value>, tex, blend: &str, paint: Vec<f64>| { d.insert("blend".into(), json!(blend)); d.insert("tint".into(), json!(paint)); Plan { d, tex } };

    if has(&["water_fancy"]) {
        // Everything the shader needs to know about waves, foam, floating debris and the depth below.
        let g = |k: &str, z: f64| f(&format!("g_fl{k}"), z); let c = |k: &str, z: [f64; 3]| lin(&or(&format!("g_v{k}"), &z)); let n = |k: &str, z: f64| i(k).unwrap_or(z);
        d.insert("sea".into(), json!({
            "fog": c("WaterFogColor", [0.5; 3]), "decay": or("g_vWaterDecayColor", &[1.0; 3])[..3], "foam": c("FoamColor", [0.7; 3]), "caustic": c("CausticsTint", [0.5; 3]), "debris": c("DebrisTint", [1.0; 3]),
            "wave": four(&two("g_vWaveScale", [15.0; 2]), &[g("WaterInitialDirection", 1.5), g("WavesSpeed", 1.0)]), "weight": [g("LowFreqWeight", 0.5), g("MedFreqWeight", 0.5), g("HighFreqWeight", 0.5), n("g_nWaveIterations", 3.0)],
            "shape": [g("WavesHeightOffset", 1.0), g("WavesSharpness", 0.5), g("WavesNormalStrength", 1.0), g("WavesPhaseOffset", 0.4)], "paint": [g("WaterRoughnessMin", 0.25), g("WaterRoughnessMax", 1.0), g("FoamMin", 0.0), g("FoamMax", 1.0)], "litter": [g("DebrisMin", 0.0), g("DebrisMax", 1.0), g("DebrisReflectance", 0.1), g("DebrisOilyness", 0.1)],
            "size": [g("FoamScale", 1.0), g("FoamWobble", 1.0), g("DebrisScale", 1.0), g("DebrisWobble", 1.0)], "edge": [g("EdgeHardness", 10.0), g("EdgeShapeEffect", 1.0), g("WaterPlaneOffset", 0.0), g("DebrisEdgeSharpness", 10.0)],
            "deep": [g("WaterFogStrength", 0.5), g("WaterDecayStrength", 8.0), g("WaterMaxDepth", 100.0), g("WaterFogShadowStrength", 0.5)], "under": [g("UnderwaterDarkening", 0.6), g("RefractionLimit", 0.1), g("DebrisNormalStrength", 1.0), g("WavesNormalJitter", 0.1)],
            "sheen": [g("Reflectance", 0.2), g("FresnelExponent", 5.0), g("ReflectionDistanceEffect", 0.5), g("EnvironmentMapBrightness", 1.0)], "spark": [g("SpecularPower", 300.0), g("SpecularNormalMultiple", 2.0), g("SpecularBloomBoostStrength", 100.0), g("SpecularBloomBoostThreshold", 0.7)],
            "light": [g("CausticUVScaleMultiple", 2.5), g("CausticDistortion", 0.5), if on("F_CAUSTICS") { g("CausticsStrength", 40.0) } else { 0.0 }, g("CausticSharpness", 0.5)], "fall": [g("CausticDepthFallOffDistance", 100.0), g("CausticShadowCutOff", 0.2), n("g_bUseTriplanarCaustics", 0.0), n("F_REFRACTION", 0.0)],
            "trace": if i("F_REFLECTION_TYPE") == Some(2.0) { json!([g("SSRStepSize", 0.1), g("SSRMaxThickness", 4.0), n("g_nSSRMaxForwardSteps", 20.0), g("SSRBrightness", 1.0)]) } else { json!([0, 0, 0, 0]) }, "mirror": n("F_REFLECTION_TYPE", 0.0),
        }));
        for (k, x, s) in [("normal", "g_tWavesNormalHeight", "g_tWaves"), ("color", "g_tDebris", "g_tColor"), ("ao", "g_tFoam", "g_tFoam"), ("metal", "g_tDebrisNormal", "g_tDebrisNormal")] { set(&mut tex, k, t(x), s); }
        return done(d, tex, blend, paint);
    }
    if has(&["water", "liquid"]) { let c = v("g_vWaterFogColor").or(v("g_vFogColor")).cloned().unwrap_or_else(|| vec![0.1, 0.16, 0.17]); d.insert("water".into(), four(&lin(&c), &[0.0])); set(&mut tex, "normal", t("g_tWavesNormalHeight").or(t("g_tNormal")), "g_tNormal"); return done(d, tex, "blend", paint); }
    if has(&["glass"]) { d.insert("glass".into(), json!(1)); blend = "blend"; }
    if (has(&["foliage"]) || on("F_TRANSMISSIVE_BACKFACE_NDOTL")) && (t("g_tTransmissiveColor").is_some() || on("F_USE_ALBEDO_FOR_TRANSMISSIVE")) { set(&mut tex, "through", if t("g_tTransmissiveColor").is_some() && !on("F_USE_ALBEDO_FOR_TRANSMISSIVE") { t("g_tTransmissiveColor") } else { t("g_tColor") }, "g_tColor"); }
    if let (true, Some(g)) = (on("F_TEXTURE_ANIMATION"), v("g_vAnimationGrid")) { d.insert("film".into(), json!([g[0], g[1], i("g_nNumAnimationCells").unwrap_or(1.0), f("g_flAnimationTimePerFrame", 0.05)])); }
    if has(&["foliage"]) && on("F_VERTEX_ANIMATION") { d.insert("sway".into(), json!(f("g_flSwayAmount", 0.2))); }

    if has(&["csgo_environment"]) {
        let mut env = vec![layer(m, 1)];
        d.insert("model".into(), four(&paint, &[f("g_flModelTintAmount", 1.0)])); paint = vec![1.0; 3];
        let fresh = on("F_USE_NEW_BLENDING"); d.insert("fresh".into(), json!(fresh as i32));
        tex.clear();
        for (k, x, s) in [("color", "g_tColor1", "g_tColor"), ("normal", "g_tNormal1", "g_tNormal"), ("tint", "g_tHeight1", "g_tHeight")] { set(&mut tex, k, t(x), s); }
        if t("g_tColor2").is_some() && has(&["blend"]) {
            env.push(layer(m, 2));
            for (k, x, s) in [("color2", "g_tColor2", "g_tColor"), ("normal2", "g_tNormal2", "g_tNormal"), ("blend", "g_tHeight2", "g_tHeight")] { set(&mut tex, k, t(x), s); }
            if on("F_ENABLE_LAYER_3") && t("g_tColor3").is_some() { env.push(layer(m, 3)); set(&mut tex, "color3", t("g_tColor3"), "g_tColor"); set(&mut tex, "height3", t("g_tHeight3"), "g_tHeight"); }
        }
        let over = on("F_SHARED_COLOR_OVERLAY") && t("g_tSharedColorOverlay").is_some();
        if over {
            set(&mut tex, "over", t("g_tSharedColorOverlay"), "g_tColor");
            let (s, o, mode, mask) = (two("g_vOverlayTexCoordScale", [1.0; 2]), two("g_vOverlayTexCoordOffset", [0.0; 2]), i("g_nColorOverlayMode").unwrap_or(0.0), i("g_nColorOverlayTintMask").unwrap_or(0.0));
            d.insert("over".into(), json!({ "uv": [s[0], s[1], o[0], o[1]], "bright": f("g_flOverlayBrightnessContrast", 1.0), "dark": f("g_flOverlayDarknessContrast", 1.0), "second": (i("g_nColorOverlayUVSet").unwrap_or(2.0) == 2.0) as i32,
                "by": if fresh { or("g_vColorOverlayLayerStrengths", &[1.0; 3])[..3].to_vec() } else { [1.0f64, 2.0, 3.0].iter().map(|n| (mode == 0.0 || mode == *n) as i32 as f64).collect::<Vec<_>>() }, "mask": if fresh { or("g_vColorOverlayTintMaskStrengths", &[0.0; 3])[..3].to_vec() } else { vec![if mask == 4.0 { 0.0 } else { 1.0 }; 3] } }));
        }
        if env.len() > 2 && !over { set(&mut tex, "normal3", t("g_tNormal3"), "g_tNormal"); } // sixteen pictures at once and no more
        d.insert("env".into(), json!(env));
        if on("F_WETNESS") {
            // Rain that has settled: `wet` is how strongly, `pool` how puddles end, `mud` what lies on their ground.
            let g = |k: &str, z: f64| f(&format!("g_f{k}"), z);
            let mut pool = [g("PuddleSedimentHeight", 0.9), g("PuddleSedimentOpacity", 0.25), g("WetEdgeSpread", 0.2), g("WetEdgeStrength", 0.5)];
            let mut mud = lin(&or("g_vPuddleSedimentColor", &[0.62, 0.56, 0.5])); mud.push(i("g_bPuddlesOnVerticalSurfaces").unwrap_or(0.0));
            let mut rain = [i("g_bWetnessUseHeightmapAdjustments").unwrap_or(0.0), g("RippleStrength", 1.0), g("PuddleHeight", 0.5), g("WetEdgeSoftness", 0.1)];
            // The newer way of layering takes other settings in the same places.
            if fresh { pool[0] = f("g_flWetnessUnderlyingHeightMapInfluence", 1.0); mud[3] = f("g_flHorizontalSurfaceTolerance", 32.0); rain[0] = f("g_flWetnessDarkeningStrength1", 1.0); }
            d.insert("wet".into(), json!([g("WetnessStrength", 1.0), g("PuddleStrength", 1.0), g("PuddleBlendSoftness", 0.1), g("PuddleRoughness", 0.02)])); d.insert("pool".into(), json!(pool)); d.insert("mud".into(), json!(mud)); d.insert("rain".into(), json!(rain));
        }
        d.insert("range".into(), json!(f("g_flBlendSoftnessDistanceModifierStrength", 1.0)));
        if masked { d.insert("cut".into(), json!(m.float("g_flAlphaTestReference1").unwrap_or_else(|| f("g_flAlphaTestReference", 0.5)))); }
        return done(d, tex, blend, paint);
    }

    set(&mut tex, "color", m.first(&["g_tColor", "g_tColor1", "g_tColorA", "g_tLayer1Color"]).map(String::from), "g_tColor");
    set(&mut tex, "normal", m.first(&["g_tNormal", "g_tNormal1", "g_tNormalA", "g_tLayer1NormalRoughness", "g_tNormalRoughness"]).map(String::from), "g_tNormal");
    set(&mut tex, "ao", m.first(&["g_tAmbientOcclusion", "g_tLayer1AmbientOcclusion"]).map(String::from), "g_tAmbientOcclusion"); set(&mut tex, "metal", t("g_tMetalness"), "g_tMetalness");
    if on("F_TINT_MASK") { set(&mut tex, "tint", t("g_tTintMask"), "g_tTintMask"); }
    if on("F_SELF_ILLUM") && t("g_tSelfIllumMask").is_some() {
        set(&mut tex, "glow", t("g_tSelfIllumMask"), "g_tColorSelfIllum");
        let k = f("g_flSelfIllumScale", 1.0) * 2f64.powf(f("g_flSelfIllumBrightness", 0.0));
        d.insert("glow".into(), four(&lin(&or("g_vSelfIllumTint", &[1.0; 3])).iter().map(|x| x * k).collect::<Vec<_>>(), &[f("g_flSelfIllumAlbedoFactor", 1.0)]));
    }
    // Older materials are only shiny where their author asked for it.
    if has(&["vertexlitgeneric", "lightmappedgeneric"]) { d.insert("shine".into(), json!([on("F_SPECULAR_DIRECT") as i32, on("F_SPECULAR_INDIRECT") as i32])); }
    if f("g_flOpacityScale", 1.0) != 1.0 { d.insert("opacity".into(), json!(f("g_flOpacityScale", 1.0))); }
    let way = i("F_DETAIL_TEXTURE").or(i("F_DETAILTEXTURE")).unwrap_or(0.0);
    if let (Some(x), true) = (m.first(&["g_tDetail", "g_tLayer1Detail"]), way == 1.0 || way == 2.0 || way == 4.0) {
        let (s, o) = (v("g_vDetailTexCoordScale").or(v("g_vLayer1DetailScale")).cloned().unwrap_or_else(|| vec![1.0; 2]), two("g_vDetailTexCoordOffset", [0.0; 2]));
        set(&mut tex, "detail", Some(x.into()), "g_tDetail");
        d.insert("detail".into(), json!({ "uv": [s[0], s[1], o[0], o[1]], "amount": v("g_vLayer1DetailTintAndBlend").map_or(f("g_flDetailBlendFactor", 1.0), |k| k[3]), "second": on("g_bUseSecondaryUvForDetailTexture") as i32 }));
        if t("g_tDetailMask").is_some_and(|x| !x.contains("default_detailmask")) && !on("F_DECAL_TEXTURE") { set(&mut tex, "detailMask", t("g_tDetailMask"), "g_tDetailMask"); }
    }
    if on("F_DECAL_TEXTURE") && t("g_tDecal").is_some() { set(&mut tex, "decal", t("g_tDecal"), "g_tDecal"); d.insert("decal2".into(), json!(has(&["complex"]) as i32)); }
    if has(&["csgo_effects"]) {
        d.insert("beam".into(), json!({ "boost": f("g_flColorBoost", 1.0), "face": [f("g_flFresnelExponent", 0.001), f("g_flFresnelFalloff", 1.0), f("g_flFresnelMin", 0.0), f("g_flFresnelMax", 1.0)], "fade": [f("g_flFadeDistance", 1.0), f("g_flFadeFalloff", 1.0), f("g_flFadeMin", 0.0), f("g_flFadeMax", 1.0)],
            "masks": ([1, 2, 3].map(|n| { let (a, b) = (two(&format!("g_vMask{n}Scale"), [1.0; 2]), two(&format!("g_vMask{n}PanSpeed"), [0.0; 2])); [a[0], a[1], b[0], b[1]] })) }));
        tex.clear();
        for (k, x, s) in [("color", "g_tColor", "g_tColor"), ("normal", "g_tMask1", "g_tMask"), ("ao", "g_tMask2", "g_tMask"), ("metal", "g_tMask3", "g_tMask")] { set(&mut tex, k, t(x), s); }
        d.insert("two".into(), json!(1));
        return done(d, tex, if on("F_ADDITIVE_BLEND") { "add" } else { "blend" }, paint);
    }
    if let (Some(x), true) = (m.first(&["g_tLayer2Color", "g_tColor2", "g_tColorB"]), on("F_LAYERS") || has(&["blend"])) {
        d.insert("layers".into(), json!(2));
        set(&mut tex, "color2", Some(x.into()), "g_tColor"); set(&mut tex, "normal2", m.first(&["g_tLayer2NormalRoughness", "g_tNormal2", "g_tNormalB"]).map(String::from), "g_tNormal"); set(&mut tex, "blend", m.first(&["g_tBlendModulation", "g_tMask", "g_tHeight1"]).map(String::from), "g_tBlendModulation");
        // How the seam is found: straight from the paint, or from a picture whose channels mean different things in each mode.
        let seam = if has(&["2way"]) { 4.0 } else { i("F_FANCY_BLENDING").unwrap_or(if t("g_tBlendModulation").is_some() { 2.0 } else { 0.0 }) };
        d.insert("seam".into(), json!(seam)); d.insert("soft".into(), json!(f("g_flBlendSoftness", 0.5)));
        for (k, x) in [("tint1", "g_vLayer1Tint"), ("tint2", "g_vLayer2Tint")] { if let Some(c) = v(x) { d.insert(k.into(), json!(lin(c))); } }
        if seam == 4.0 { d.insert("uv2".into(), json!(two("g_vTexCoordScale2", [1.0; 2]))); if on("F_ENABLE_TINT_MASKS") { set(&mut tex, "tint", t("g_tTintMask"), "g_tTintMask"); d.insert("tintB".into(), json!(if t("g_tTintMaskB").is_some() { 1.0 } else { v("TextureTintMaskB").map_or(1.0, |x| x[0]) })); } }
    }
    if has(&["3layer_parallax"]) && t("g_tLayer1Color").is_some() {
        // Dirty glass one cannot look through: dirt, and two pictures that seem to lie behind it.
        set(&mut tex, "color2", t("g_tLayer1Color"), "g_tColor"); set(&mut tex, "deep", t("g_tLayer2Color"), "g_tColor"); set(&mut tex, "blend", t("g_tLayer0Mask"), "g_tMask"); tex.retain(|e| e.0 != "tint");
        d.insert("behind".into(), json!(([1, 2].map(|n| ["Offset", "RefractionAmount", "RoughnessBlurMin", "RoughnessBlurMax"].map(|k| f(&format!("g_flLayer{n}{k}"), 0.0))))));
        // Some let daylight in: what lies behind them glows, coloured by a picture of the outside.
        let lit = [1, 2].map(|n| lin(&or(&format!("g_vLayer{n}EmissiveTint"), &[1.0; 3])).iter().map(|x| x * f(&format!("g_flLayer{n}EmissiveLevel"), 0.0)).collect::<Vec<_>>());
        if lit.iter().flatten().any(|x| *x > 0.0) { d.insert("shining".into(), json!([four(&lit[0], &[0.0]), four(&lit[1], &[f("g_flLayer2EmissiveFresnel", 0.0)])])); if on("F_SECOND_LAYER_CUBEMAP") { set(&mut tex, "around", t("g_tLayer2Cubemap"), "g_tColor"); } }
    }
    let (s, o) = (v("g_vTexCoordScale").or(v("g_vTexCoordScale1")), v("g_vTexCoordOffset").or(v("g_vTexCoordOffset1")).cloned().unwrap_or_else(|| vec![0.0; 2]));
    if let Some(s) = s.filter(|s| s[0] != 1.0 || s[1] != 1.0 || o[0] != 0.0 || o[1] != 0.0) { d.insert("uv".into(), json!([s[0], s[1], o[0], o[1]])); }
    if let Some(s) = v("g_vTexCoordScrollSpeed").filter(|s| s[0] != 0.0 || s[1] != 0.0) { d.insert("scroll".into(), json!([s[0], s[1]])); }
    if f("g_flMetalness", 0.0) != 0.0 { d.insert("metalness".into(), json!(f("g_flMetalness", 0.0))); }
    // Without a picture of its own, how metallic a spot is hides in the alpha of the colour.
    if on("F_METALNESS_TEXTURE") && t("g_tMetalness").is_none() && !masked && !on("F_TRANSLUCENT") { d.insert("metalAlpha".into(), json!(1)); }
    if d.contains_key("glass") { set(&mut tex, "color", m.first(&["g_tGlassDust", "g_tColor"]).map(String::from), "g_tColor"); set(&mut tex, "tint", t("g_tGlassTintColor"), "g_tColor"); d.insert("clear".into(), json!(two("g_flTranslucencyRemap", [0.0, 1.0]))); }
    done(d, tex, blend, paint)
}

