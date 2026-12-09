//! Celestia Model (`.cmod`) ASCII and binary parser and writer (`FR-022`).
//!
//! Supports all vertex semantics (`position`, `normal`, `color0`, `color1`, `tangent`,
//! `texcoord0..3`, `pointsize`), formats (`f1..f4`, `ub4`), primitive groups (`trilist`,
//! `tristrip`, `trifan`, `linelist`, `linestrip`, `points`, `sprites`), and materials,
//! achieving byte-for-byte binary round-trip parity with Celestia's `modelfile.cpp`.

use std::error::Error;
use std::fmt;

use alestia_util::{BinaryError, BinaryReader, BinaryWriter, TokenType, Tokenizer};

/// 16-byte header identifying an ASCII `.cmod` file.
pub const CMOD_HEADER_ASCII: &[u8; 16] = b"#celmodel__ascii";
/// 16-byte header identifying a binary `.cmod` file.
pub const CMOD_HEADER_BINARY: &[u8; 16] = b"#celmodel_binary";

/// Maximum permitted vertices per mesh (OOM guard).
pub const MAX_CMOD_VERTICES: usize = 50_000_000;
/// Maximum permitted indices per primitive group (OOM guard).
pub const MAX_CMOD_INDICES: usize = 100_000_000;
/// Maximum vertex attributes per vertex description (matching Celestia).
pub const MAX_VERTEX_ATTRIBUTES: usize = 16;

/// Errors returned by `.cmod` or `.3ds` model loaders and writers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelError {
    /// Unexpected end of binary buffer.
    Binary(BinaryError),
    /// Invalid file header, token, semantic, format, or syntax.
    InvalidFormat(String),
    /// Out-of-range vertex index in a mesh face or primitive group (upstream `#2788`).
    IndexOutOfBounds {
        /// Face or primitive-group element index.
        face: usize,
        /// Invalid vertex/face index value.
        index: usize,
        /// Total available vertex or face count.
        vertex_count: usize,
    },
    /// Declared count exceeded safety cap or `u16`/`u32` format limits.
    ResourceLimitExceeded {
        /// Human-readable resource name.
        resource: &'static str,
        /// Declared count.
        count: usize,
        /// Permitted maximum.
        limit: usize,
    },
}

impl fmt::Display for ModelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Binary(err) => write!(f, "binary model error: {err}"),
            Self::InvalidFormat(msg) => write!(f, "invalid model format: {msg}"),
            Self::IndexOutOfBounds {
                face,
                index,
                vertex_count,
            } => write!(
                f,
                "index out of bounds at element {face}: index {index} >= count {vertex_count}"
            ),
            Self::ResourceLimitExceeded {
                resource,
                count,
                limit,
            } => write!(
                f,
                "resource limit exceeded for {resource}: {count} > {limit}"
            ),
        }
    }
}

impl Error for ModelError {}

impl From<BinaryError> for ModelError {
    fn from(value: BinaryError) -> Self {
        Self::Binary(value)
    }
}

/// RGB material color with IEEE `f32` channels matching Celestia's `cmod::Color`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CmodColor {
    /// Red channel.
    pub r: f32,
    /// Green channel.
    pub g: f32,
    /// Blue channel.
    pub b: f32,
}

impl CmodColor {
    /// Black `(0.0, 0.0, 0.0)`.
    pub const BLACK: Self = Self::new(0.0, 0.0, 0.0);

    /// Construct an RGB [`CmodColor`].
    #[must_use]
    pub const fn new(r: f32, g: f32, b: f32) -> Self {
        Self { r, g, b }
    }

    /// Return `true` when all three channels are bitwise equal to zero.
    #[must_use]
    pub fn is_default_black(self) -> bool {
        self.r == 0.0 && self.g == 0.0 && self.b == 0.0
    }
}

/// Material alpha blending mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(i16)]
pub enum BlendMode {
    /// Standard alpha blending (`normal`).
    #[default]
    Normal = 0,
    /// Additive blending (`add`).
    Additive = 1,
    /// Premultiplied alpha blending (`premultiplied`).
    PremultipliedAlpha = 2,
}

impl BlendMode {
    const fn from_i16(raw: i16) -> Option<Self> {
        match raw {
            0 => Some(Self::Normal),
            1 => Some(Self::Additive),
            2 => Some(Self::PremultipliedAlpha),
            _ => None,
        }
    }

    fn parse_ascii(name: &str) -> Option<Self> {
        match name {
            "normal" => Some(Self::Normal),
            "add" => Some(Self::Additive),
            "premultiplied" => Some(Self::PremultipliedAlpha),
            _ => None,
        }
    }

    const fn as_ascii(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Additive => "add",
            Self::PremultipliedAlpha => "premultiplied",
        }
    }
}

/// Texture map slot semantics in a [`CmodMaterial`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(i16)]
pub enum TextureSemantic {
    /// Diffuse color texture (`texture0`).
    DiffuseMap = 0,
    /// Tangent-space normal map (`normalmap`).
    NormalMap = 1,
    /// Specular mask texture (`specularmap`).
    SpecularMap = 2,
    /// Emissive/self-illumination texture (`emissivemap`).
    EmissiveMap = 3,
}

impl TextureSemantic {
    /// Ordered array of all four texture semantics.
    pub const ALL: [Self; 4] = [
        Self::DiffuseMap,
        Self::NormalMap,
        Self::SpecularMap,
        Self::EmissiveMap,
    ];

    const fn from_i16(raw: i16) -> Option<Self> {
        match raw {
            0 => Some(Self::DiffuseMap),
            1 => Some(Self::NormalMap),
            2 => Some(Self::SpecularMap),
            3 => Some(Self::EmissiveMap),
            _ => None,
        }
    }

    fn parse_ascii(name: &str) -> Option<Self> {
        match name {
            "texture0" => Some(Self::DiffuseMap),
            "normalmap" => Some(Self::NormalMap),
            "specularmap" => Some(Self::SpecularMap),
            "emissivemap" => Some(Self::EmissiveMap),
            _ => None,
        }
    }

    const fn as_ascii(self) -> &'static str {
        match self {
            Self::DiffuseMap => "texture0",
            Self::NormalMap => "normalmap",
            Self::SpecularMap => "specularmap",
            Self::EmissiveMap => "emissivemap",
        }
    }

    /// Return `true` when this texture slot stores linear data (normal/specular maps).
    #[must_use]
    pub const fn is_linear(self) -> bool {
        matches!(self, Self::NormalMap | Self::SpecularMap)
    }
}

/// Surface material definition inside a [`CmodModel`].
#[derive(Clone, Debug, PartialEq)]
pub struct CmodMaterial {
    /// Diffuse RGB color (default black).
    pub diffuse: CmodColor,
    /// Emissive RGB color (default black).
    pub emissive: CmodColor,
    /// Specular RGB color (default black).
    pub specular: CmodColor,
    /// Specular exponent (default `1.0`).
    pub specular_power: f32,
    /// Opacity in `0.0..=1.0` (default `1.0`).
    pub opacity: f32,
    /// Blending mode (default [`BlendMode::Normal`]).
    pub blend: BlendMode,
    /// Optional texture paths indexed by [`TextureSemantic`] (`0..4`).
    pub maps: [Option<String>; 4],
}

impl Default for CmodMaterial {
    fn default() -> Self {
        Self {
            diffuse: CmodColor::BLACK,
            emissive: CmodColor::BLACK,
            specular: CmodColor::BLACK,
            specular_power: 1.0,
            opacity: 1.0,
            blend: BlendMode::Normal,
            maps: [None, None, None, None],
        }
    }
}

impl CmodMaterial {
    /// Retrieve the texture path for `semantic`, if set.
    #[must_use]
    pub fn map(&self, semantic: TextureSemantic) -> Option<&str> {
        self.maps[semantic as usize].as_deref()
    }

    /// Assign a texture path for `semantic`.
    pub fn set_map(&mut self, semantic: TextureSemantic, path: impl Into<String>) {
        self.maps[semantic as usize] = Some(path.into());
    }
}

/// Vertex attribute semantic identifier matching Celestia's `VertexAttributeSemantic`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(i16)]
pub enum VertexAttributeSemantic {
    /// 3D vertex position (`position`).
    Position = 0,
    /// Primary vertex color (`color0`).
    Color0 = 1,
    /// Secondary vertex color (`color1`).
    Color1 = 2,
    /// Surface normal vector (`normal`).
    Normal = 3,
    /// Surface tangent vector (`tangent`).
    Tangent = 4,
    /// Texture coordinate set 0 (`texcoord0`).
    Texture0 = 5,
    /// Texture coordinate set 1 (`texcoord1`).
    Texture1 = 6,
    /// Texture coordinate set 2 (`texcoord2`).
    Texture2 = 7,
    /// Texture coordinate set 3 (`texcoord3`).
    Texture3 = 8,
    /// Point/sprite diameter (`pointsize`).
    PointSize = 9,
}

impl VertexAttributeSemantic {
    const fn from_i16(raw: i16) -> Option<Self> {
        match raw {
            0 => Some(Self::Position),
            1 => Some(Self::Color0),
            2 => Some(Self::Color1),
            3 => Some(Self::Normal),
            4 => Some(Self::Tangent),
            5 => Some(Self::Texture0),
            6 => Some(Self::Texture1),
            7 => Some(Self::Texture2),
            8 => Some(Self::Texture3),
            9 => Some(Self::PointSize),
            _ => None,
        }
    }

    fn parse_ascii(name: &str) -> Option<Self> {
        match name {
            "position" => Some(Self::Position),
            "color0" => Some(Self::Color0),
            "color1" => Some(Self::Color1),
            "normal" => Some(Self::Normal),
            "tangent" => Some(Self::Tangent),
            "texcoord0" => Some(Self::Texture0),
            "texcoord1" => Some(Self::Texture1),
            "texcoord2" => Some(Self::Texture2),
            "texcoord3" => Some(Self::Texture3),
            "pointsize" => Some(Self::PointSize),
            _ => None,
        }
    }

    const fn as_ascii(self) -> &'static str {
        match self {
            Self::Position => "position",
            Self::Color0 => "color0",
            Self::Color1 => "color1",
            Self::Normal => "normal",
            Self::Tangent => "tangent",
            Self::Texture0 => "texcoord0",
            Self::Texture1 => "texcoord1",
            Self::Texture2 => "texcoord2",
            Self::Texture3 => "texcoord3",
            Self::PointSize => "pointsize",
        }
    }
}

/// Vertex attribute storage format matching Celestia's `VertexAttributeFormat`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(i16)]
pub enum VertexAttributeFormat {
    /// Single `f32` (`f1`).
    Float1 = 0,
    /// Two `f32`s (`f2`).
    Float2 = 1,
    /// Three `f32`s (`f32; 3`, `f3`).
    Float3 = 2,
    /// Four `f32`s (`f32; 4`, `f4`).
    Float4 = 3,
    /// Four packed `u8`s (`ub4`).
    UByte4 = 4,
}

impl VertexAttributeFormat {
    const fn from_i16(raw: i16) -> Option<Self> {
        match raw {
            0 => Some(Self::Float1),
            1 => Some(Self::Float2),
            2 => Some(Self::Float3),
            3 => Some(Self::Float4),
            4 => Some(Self::UByte4),
            _ => None,
        }
    }

    fn parse_ascii(name: &str) -> Option<Self> {
        match name {
            "f1" => Some(Self::Float1),
            "f2" => Some(Self::Float2),
            "f3" => Some(Self::Float3),
            "f4" => Some(Self::Float4),
            "ub4" => Some(Self::UByte4),
            _ => None,
        }
    }

    const fn as_ascii(self) -> &'static str {
        match self {
            Self::Float1 => "f1",
            Self::Float2 => "f2",
            Self::Float3 => "f3",
            Self::Float4 => "f4",
            Self::UByte4 => "ub4",
        }
    }

    /// Number of 32-bit words (`u32`) occupied by one attribute instance.
    #[must_use]
    pub const fn size_words(self) -> usize {
        match self {
            Self::Float1 | Self::UByte4 => 1,
            Self::Float2 => 2,
            Self::Float3 => 3,
            Self::Float4 => 4,
        }
    }
}

/// Single vertex attribute slot inside a [`VertexDescription`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VertexAttribute {
    /// Attribute semantic.
    pub semantic: VertexAttributeSemantic,
    /// Attribute component format.
    pub format: VertexAttributeFormat,
    /// Offset in 32-bit words from the start of a vertex record.
    pub offset_words: usize,
}

/// Layout of interleaved vertex data in a [`CmodMesh`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VertexDescription {
    attributes: Vec<VertexAttribute>,
    stride_words: usize,
}

impl VertexDescription {
    /// Construct a [`VertexDescription`] from `(semantic, format)` pairs, computing offsets.
    #[must_use]
    pub fn new(specs: &[(VertexAttributeSemantic, VertexAttributeFormat)]) -> Self {
        let mut attributes = Vec::with_capacity(specs.len());
        let mut offset = 0_usize;
        for &(semantic, format) in specs {
            attributes.push(VertexAttribute {
                semantic,
                format,
                offset_words: offset,
            });
            offset += format.size_words();
        }
        Self {
            attributes,
            stride_words: offset,
        }
    }

    /// Borrow all vertex attribute descriptors.
    #[must_use]
    pub fn attributes(&self) -> &[VertexAttribute] {
        &self.attributes
    }

    /// Vertex stride in 32-bit words.
    #[must_use]
    pub const fn stride_words(&self) -> usize {
        self.stride_words
    }

    /// Vertex stride in bytes.
    #[must_use]
    pub const fn stride_bytes(&self) -> usize {
        self.stride_words * 4
    }

    /// Look up an attribute by semantic.
    #[must_use]
    pub fn find(&self, semantic: VertexAttributeSemantic) -> Option<VertexAttribute> {
        self.attributes
            .iter()
            .copied()
            .find(|a| a.semantic == semantic)
    }
}

/// Primitive topology type for a [`PrimitiveGroup`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(i16)]
pub enum PrimitiveGroupType {
    /// Independent triangles (`trilist`).
    TriList = 0,
    /// Connected triangle strip (`tristrip`).
    TriStrip = 1,
    /// Triangle fan (`trifan`).
    TriFan = 2,
    /// Independent line segments (`linelist`).
    LineList = 3,
    /// Connected line strip (`linestrip`).
    LineStrip = 4,
    /// Independent points (`points`).
    PointList = 5,
    /// Camera-facing point sprites (`sprites`).
    SpriteList = 6,
}

impl PrimitiveGroupType {
    const fn from_i16(raw: i16) -> Option<Self> {
        match raw {
            0 => Some(Self::TriList),
            1 => Some(Self::TriStrip),
            2 => Some(Self::TriFan),
            3 => Some(Self::LineList),
            4 => Some(Self::LineStrip),
            5 => Some(Self::PointList),
            6 => Some(Self::SpriteList),
            _ => None,
        }
    }

    fn parse_ascii(name: &str) -> Option<Self> {
        match name {
            "trilist" => Some(Self::TriList),
            "tristrip" => Some(Self::TriStrip),
            "trifan" => Some(Self::TriFan),
            "linelist" => Some(Self::LineList),
            "linestrip" => Some(Self::LineStrip),
            "points" => Some(Self::PointList),
            "sprites" => Some(Self::SpriteList),
            _ => None,
        }
    }

    const fn as_ascii(self) -> &'static str {
        match self {
            Self::TriList => "trilist",
            Self::TriStrip => "tristrip",
            Self::TriFan => "trifan",
            Self::LineList => "linelist",
            Self::LineStrip => "linestrip",
            Self::PointList => "points",
            Self::SpriteList => "sprites",
        }
    }
}

/// Indexed primitive group referencing vertices in its enclosing [`CmodMesh`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrimitiveGroup {
    /// Primitive topology.
    pub prim: PrimitiveGroupType,
    /// Index into [`CmodModel::materials`], or `u32::MAX` (`-1` in ASCII) for none.
    pub material_index: u32,
    /// Vertex indices (all guaranteed `< vertex_count` when parsed).
    pub indices: Vec<u32>,
}

/// Single interleaved-vertex mesh in a [`CmodModel`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CmodMesh {
    /// Vertex attribute layout.
    pub vertex_desc: VertexDescription,
    /// Number of vertices in `vertex_data`.
    pub vertex_count: u32,
    /// Interleaved 32-bit word buffer (`f32::to_bits` for floats, LE packed `[u8; 4]` for `ub4`).
    pub vertex_data: Vec<u32>,
    /// Primitive draw groups.
    pub groups: Vec<PrimitiveGroup>,
}

/// Complete `.cmod` 3D model containing materials and meshes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CmodModel {
    /// Material table referenced by primitive groups.
    pub materials: Vec<CmodMaterial>,
    /// Mesh geometry blocks.
    pub meshes: Vec<CmodMesh>,
}

/// Auto-detect and parse either an ASCII (`#celmodel__ascii`) or binary (`#celmodel_binary`) CMOD.
///
/// # Errors
/// Returns [`ModelError`] if the 16-byte header is invalid or the model data is malformed.
pub fn load_cmod(bytes: &[u8]) -> Result<CmodModel, ModelError> {
    if bytes.len() < 16 {
        return Err(ModelError::InvalidFormat(String::from(
            "CMOD input shorter than 16-byte header",
        )));
    }
    let (header, body) = bytes.split_at(16);
    if header == CMOD_HEADER_BINARY {
        load_cmod_binary_body(body)
    } else if header == CMOD_HEADER_ASCII {
        let text = std::str::from_utf8(body).map_err(|err| {
            ModelError::InvalidFormat(format!("invalid UTF-8 in ASCII CMOD: {err}"))
        })?;
        load_cmod_ascii_body(text)
    } else {
        Err(ModelError::InvalidFormat(String::from(
            "unrecognized CMOD header (expected '#celmodel__ascii' or '#celmodel_binary')",
        )))
    }
}

/// Parse an ASCII `.cmod` document including its `#celmodel__ascii` header.
///
/// # Errors
/// Returns [`ModelError`] if the header or ASCII CMOD syntax is invalid.
pub fn load_cmod_ascii(input: &str) -> Result<CmodModel, ModelError> {
    let body = input.strip_prefix("#celmodel__ascii").ok_or_else(|| {
        ModelError::InvalidFormat(String::from("missing '#celmodel__ascii' header"))
    })?;
    load_cmod_ascii_body(body)
}

/// Parse a binary `.cmod` buffer including its `#celmodel_binary` header.
///
/// # Errors
/// Returns [`ModelError`] if the header or binary CMOD tokens/bounds are invalid.
pub fn load_cmod_binary(bytes: &[u8]) -> Result<CmodModel, ModelError> {
    let body = bytes.strip_prefix(CMOD_HEADER_BINARY).ok_or_else(|| {
        ModelError::InvalidFormat(String::from("missing '#celmodel_binary' header"))
    })?;
    load_cmod_binary_body(body)
}

// ============================================================================
// Binary CMOD token IDs (matching src/celmodel/modelfile.cpp)
// ============================================================================

const TOK_MATERIAL: i16 = 1001;
const TOK_END_MATERIAL: i16 = 1002;
const TOK_DIFFUSE: i16 = 1003;
const TOK_SPECULAR: i16 = 1004;
const TOK_SPEC_POWER: i16 = 1005;
const TOK_OPACITY: i16 = 1006;
const TOK_TEXTURE: i16 = 1007;
const TOK_MESH: i16 = 1009;
const TOK_END_MESH: i16 = 1010;
const TOK_VERTEX_DESC: i16 = 1011;
const TOK_END_VERTEX_DESC: i16 = 1012;
const TOK_VERTICES: i16 = 1013;
const TOK_EMISSIVE: i16 = 1014;
const TOK_BLEND: i16 = 1015;

const TYPE_FLOAT1: i16 = 1;
const TYPE_STRING: i16 = 5;
const TYPE_COLOR: i16 = 7;

fn load_cmod_binary_body(body: &[u8]) -> Result<CmodModel, ModelError> {
    let mut r = BinaryReader::new(body);
    let mut model = CmodModel::default();
    let mut seen_meshes = false;

    while r.remaining() > 0 {
        let tok = r.read_le_i16()?;
        match tok {
            TOK_MATERIAL => {
                if seen_meshes {
                    return Err(ModelError::InvalidFormat(String::from(
                        "materials must be defined before meshes",
                    )));
                }
                model.materials.push(read_binary_material(&mut r)?);
            }
            TOK_MESH => {
                seen_meshes = true;
                model.meshes.push(read_binary_mesh(&mut r)?);
            }
            other => {
                return Err(ModelError::InvalidFormat(format!(
                    "unknown binary CMOD block token {other}"
                )));
            }
        }
    }

    Ok(model)
}

fn read_binary_color(r: &mut BinaryReader<'_>) -> Result<CmodColor, ModelError> {
    let ty = r.read_le_i16()?;
    if ty != TYPE_COLOR {
        return Err(ModelError::InvalidFormat(format!(
            "expected Color type ({TYPE_COLOR}), found {ty}"
        )));
    }
    Ok(CmodColor::new(
        r.read_le_f32()?,
        r.read_le_f32()?,
        r.read_le_f32()?,
    ))
}

fn read_binary_float1(r: &mut BinaryReader<'_>) -> Result<f32, ModelError> {
    let ty = r.read_le_i16()?;
    if ty != TYPE_FLOAT1 {
        return Err(ModelError::InvalidFormat(format!(
            "expected Float1 type ({TYPE_FLOAT1}), found {ty}"
        )));
    }
    Ok(r.read_le_f32()?)
}

fn read_binary_string(r: &mut BinaryReader<'_>) -> Result<String, ModelError> {
    let ty = r.read_le_i16()?;
    if ty != TYPE_STRING {
        return Err(ModelError::InvalidFormat(format!(
            "expected String type ({TYPE_STRING}), found {ty}"
        )));
    }
    let len = usize::from(r.read_le_u16()?);
    let bytes = r.read_bytes(len)?;
    std::str::from_utf8(bytes)
        .map(str::to_owned)
        .map_err(|err| ModelError::InvalidFormat(format!("invalid UTF-8 in CMOD string: {err}")))
}

fn read_binary_material(r: &mut BinaryReader<'_>) -> Result<CmodMaterial, ModelError> {
    let mut mat = CmodMaterial::default();
    loop {
        let tok = r.read_le_i16()?;
        match tok {
            TOK_END_MATERIAL => return Ok(mat),
            TOK_DIFFUSE => mat.diffuse = read_binary_color(r)?,
            TOK_SPECULAR => mat.specular = read_binary_color(r)?,
            TOK_EMISSIVE => mat.emissive = read_binary_color(r)?,
            TOK_SPEC_POWER => mat.specular_power = read_binary_float1(r)?,
            TOK_OPACITY => mat.opacity = read_binary_float1(r)?,
            TOK_BLEND => {
                let raw = r.read_le_i16()?;
                mat.blend = BlendMode::from_i16(raw).ok_or_else(|| {
                    ModelError::InvalidFormat(format!("invalid binary blend mode {raw}"))
                })?;
            }
            TOK_TEXTURE => {
                let raw_sem = r.read_le_i16()?;
                let sem = TextureSemantic::from_i16(raw_sem).ok_or_else(|| {
                    ModelError::InvalidFormat(format!("invalid binary texture semantic {raw_sem}"))
                })?;
                let path = read_binary_string(r)?;
                if !path.is_empty() {
                    mat.set_map(sem, path);
                }
            }
            other => {
                return Err(ModelError::InvalidFormat(format!(
                    "unknown binary material token {other}"
                )));
            }
        }
    }
}

fn read_binary_vertex_desc(r: &mut BinaryReader<'_>) -> Result<VertexDescription, ModelError> {
    let tok = r.read_le_i16()?;
    if tok != TOK_VERTEX_DESC {
        return Err(ModelError::InvalidFormat(format!(
            "expected VertexDesc token ({TOK_VERTEX_DESC}), found {tok}"
        )));
    }
    let mut specs = Vec::new();
    loop {
        let sem_raw = r.read_le_i16()?;
        if sem_raw == TOK_END_VERTEX_DESC {
            break;
        }
        let sem = VertexAttributeSemantic::from_i16(sem_raw).ok_or_else(|| {
            ModelError::InvalidFormat(format!("invalid binary vertex semantic {sem_raw}"))
        })?;
        let fmt_raw = r.read_le_i16()?;
        let fmt = VertexAttributeFormat::from_i16(fmt_raw).ok_or_else(|| {
            ModelError::InvalidFormat(format!("invalid binary vertex format {fmt_raw}"))
        })?;
        if specs.len() >= MAX_VERTEX_ATTRIBUTES {
            return Err(ModelError::ResourceLimitExceeded {
                resource: "CMOD vertex attributes",
                count: specs.len() + 1,
                limit: MAX_VERTEX_ATTRIBUTES,
            });
        }
        specs.push((sem, fmt));
    }
    if specs.is_empty() {
        return Err(ModelError::InvalidFormat(String::from(
            "vertex description cannot be empty",
        )));
    }
    Ok(VertexDescription::new(&specs))
}

fn read_binary_mesh(r: &mut BinaryReader<'_>) -> Result<CmodMesh, ModelError> {
    let vertex_desc = read_binary_vertex_desc(r)?;

    let vtok = r.read_le_i16()?;
    if vtok != TOK_VERTICES {
        return Err(ModelError::InvalidFormat(format!(
            "expected Vertices token ({TOK_VERTICES}), found {vtok}"
        )));
    }
    let vertex_count = r.read_le_u32()?;
    let vcount_usize = usize::try_from(vertex_count).unwrap_or(usize::MAX);
    if vcount_usize > MAX_CMOD_VERTICES {
        return Err(ModelError::ResourceLimitExceeded {
            resource: "CMOD vertices",
            count: vcount_usize,
            limit: MAX_CMOD_VERTICES,
        });
    }

    let total_words = vcount_usize
        .checked_mul(vertex_desc.stride_words())
        .ok_or_else(|| ModelError::InvalidFormat(String::from("vertex buffer size overflow")))?;
    let mut vertex_data = Vec::with_capacity(total_words);
    for _ in 0..vcount_usize {
        for attr in vertex_desc.attributes() {
            match attr.format {
                VertexAttributeFormat::UByte4 => {
                    let bytes = r.read_array::<4>()?;
                    vertex_data.push(u32::from_le_bytes(bytes));
                }
                fmt => {
                    for _ in 0..fmt.size_words() {
                        vertex_data.push(r.read_le_f32()?.to_bits());
                    }
                }
            }
        }
    }

    let mut groups = Vec::new();
    loop {
        let tok = r.read_le_i16()?;
        if tok == TOK_END_MESH {
            break;
        }
        let prim = PrimitiveGroupType::from_i16(tok).ok_or_else(|| {
            ModelError::InvalidFormat(format!("invalid binary primitive group type {tok}"))
        })?;
        let material_index = r.read_le_u32()?;
        let index_count = usize::try_from(r.read_le_u32()?).unwrap_or(usize::MAX);
        if index_count > MAX_CMOD_INDICES {
            return Err(ModelError::ResourceLimitExceeded {
                resource: "CMOD primitive indices",
                count: index_count,
                limit: MAX_CMOD_INDICES,
            });
        }
        let mut indices = Vec::with_capacity(index_count);
        for i in 0..index_count {
            let idx = r.read_le_u32()?;
            if idx >= vertex_count {
                return Err(ModelError::IndexOutOfBounds {
                    face: i,
                    index: usize::try_from(idx).unwrap_or(usize::MAX),
                    vertex_count: vcount_usize,
                });
            }
            indices.push(idx);
        }
        groups.push(PrimitiveGroup {
            prim,
            material_index,
            indices,
        });
    }

    Ok(CmodMesh {
        vertex_desc,
        vertex_count,
        vertex_data,
        groups,
    })
}

// ============================================================================
// ASCII CMOD loader
// ============================================================================

fn load_cmod_ascii_body(body: &str) -> Result<CmodModel, ModelError> {
    let mut tok = Tokenizer::from_str(body);
    let mut model = CmodModel::default();
    let mut seen_meshes = false;

    while tok.next_token() != TokenType::End {
        let block = tok
            .name_value()
            .ok_or_else(|| {
                ModelError::InvalidFormat(format!(
                    "line {}: expected 'material' or 'mesh'",
                    tok.line_number()
                ))
            })?
            .to_owned();
        match block.as_str() {
            "material" => {
                if seen_meshes {
                    return Err(ModelError::InvalidFormat(String::from(
                        "materials must be defined before meshes",
                    )));
                }
                model.materials.push(read_ascii_material(&mut tok)?);
            }
            "mesh" => {
                seen_meshes = true;
                model.meshes.push(read_ascii_mesh(&mut tok)?);
            }
            other => {
                return Err(ModelError::InvalidFormat(format!(
                    "line {}: unknown CMOD block '{other}'",
                    tok.line_number()
                )));
            }
        }
    }

    Ok(model)
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "CMOD scalar fields are IEEE f32 matching Celestia modelfile.cpp"
)]
fn read_ascii_f32(tok: &mut Tokenizer<'_>) -> Result<f32, ModelError> {
    if tok.next_token() != TokenType::Number {
        return Err(ModelError::InvalidFormat(format!(
            "line {}: expected numeric literal",
            tok.line_number()
        )));
    }
    let val = tok.number_f64().ok_or_else(|| {
        ModelError::InvalidFormat(format!("line {}: missing number", tok.line_number()))
    })?;
    Ok(val as f32)
}

fn read_ascii_u8(tok: &mut Tokenizer<'_>) -> Result<u8, ModelError> {
    if tok.next_token() != TokenType::Number {
        return Err(ModelError::InvalidFormat(format!(
            "line {}: expected byte literal",
            tok.line_number()
        )));
    }
    let val = tok.number_i64().ok_or_else(|| {
        ModelError::InvalidFormat(format!("line {}: expected integer byte", tok.line_number()))
    })?;
    u8::try_from(val).map_err(|_| {
        ModelError::InvalidFormat(format!(
            "line {}: ub4 component {val} out of 0..=255 range",
            tok.line_number()
        ))
    })
}

fn read_ascii_u32(tok: &mut Tokenizer<'_>) -> Result<u32, ModelError> {
    if tok.next_token() != TokenType::Number {
        return Err(ModelError::InvalidFormat(format!(
            "line {}: expected unsigned integer",
            tok.line_number()
        )));
    }
    let val = tok.number_i64().ok_or_else(|| {
        ModelError::InvalidFormat(format!("line {}: expected integer", tok.line_number()))
    })?;
    u32::try_from(val).map_err(|_| {
        ModelError::InvalidFormat(format!(
            "line {}: negative integer {val}",
            tok.line_number()
        ))
    })
}

fn read_ascii_color(tok: &mut Tokenizer<'_>) -> Result<CmodColor, ModelError> {
    Ok(CmodColor::new(
        read_ascii_f32(tok)?,
        read_ascii_f32(tok)?,
        read_ascii_f32(tok)?,
    ))
}

fn read_ascii_material(tok: &mut Tokenizer<'_>) -> Result<CmodMaterial, ModelError> {
    let mut mat = CmodMaterial::default();
    loop {
        if tok.next_token() != TokenType::Name {
            return Err(ModelError::InvalidFormat(format!(
                "line {}: expected material attribute or 'end_material'",
                tok.line_number()
            )));
        }
        let prop = tok.name_value().unwrap_or("").to_owned();
        match prop.as_str() {
            "end_material" => return Ok(mat),
            "diffuse" => mat.diffuse = read_ascii_color(tok)?,
            "specular" => mat.specular = read_ascii_color(tok)?,
            "emissive" => mat.emissive = read_ascii_color(tok)?,
            "specpower" => mat.specular_power = read_ascii_f32(tok)?,
            "opacity" => mat.opacity = read_ascii_f32(tok)?,
            "blend" => {
                if tok.next_token() != TokenType::Name {
                    return Err(ModelError::InvalidFormat(format!(
                        "line {}: expected blend mode name",
                        tok.line_number()
                    )));
                }
                let mode_str = tok.name_value().unwrap_or("");
                mat.blend = BlendMode::parse_ascii(mode_str).ok_or_else(|| {
                    ModelError::InvalidFormat(format!(
                        "line {}: invalid blend mode '{mode_str}'",
                        tok.line_number()
                    ))
                })?;
            }
            other => {
                let sem = TextureSemantic::parse_ascii(other).ok_or_else(|| {
                    ModelError::InvalidFormat(format!(
                        "line {}: unknown material property '{other}'",
                        tok.line_number()
                    ))
                })?;
                if tok.next_token() != TokenType::String {
                    return Err(ModelError::InvalidFormat(format!(
                        "line {}: expected texture filename string",
                        tok.line_number()
                    )));
                }
                let path = tok.string_value().unwrap_or("").to_owned();
                if !path.is_empty() {
                    mat.set_map(sem, path);
                }
            }
        }
    }
}

fn read_ascii_vertex_desc(tok: &mut Tokenizer<'_>) -> Result<VertexDescription, ModelError> {
    if tok.next_token() != TokenType::Name || tok.name_value() != Some("vertexdesc") {
        return Err(ModelError::InvalidFormat(format!(
            "line {}: expected 'vertexdesc'",
            tok.line_number()
        )));
    }
    let mut specs = Vec::new();
    loop {
        if tok.next_token() != TokenType::Name {
            return Err(ModelError::InvalidFormat(format!(
                "line {}: expected vertex attribute semantic or 'end_vertexdesc'",
                tok.line_number()
            )));
        }
        let sem_str = tok.name_value().unwrap_or("").to_owned();
        if sem_str == "end_vertexdesc" {
            break;
        }
        let sem = VertexAttributeSemantic::parse_ascii(&sem_str).ok_or_else(|| {
            ModelError::InvalidFormat(format!(
                "line {}: unknown vertex semantic '{sem_str}'",
                tok.line_number()
            ))
        })?;
        if tok.next_token() != TokenType::Name {
            return Err(ModelError::InvalidFormat(format!(
                "line {}: expected vertex attribute format",
                tok.line_number()
            )));
        }
        let fmt_str = tok.name_value().unwrap_or("");
        let fmt = VertexAttributeFormat::parse_ascii(fmt_str).ok_or_else(|| {
            ModelError::InvalidFormat(format!(
                "line {}: unknown vertex format '{fmt_str}'",
                tok.line_number()
            ))
        })?;
        if specs.len() >= MAX_VERTEX_ATTRIBUTES {
            return Err(ModelError::ResourceLimitExceeded {
                resource: "CMOD vertex attributes",
                count: specs.len() + 1,
                limit: MAX_VERTEX_ATTRIBUTES,
            });
        }
        specs.push((sem, fmt));
    }
    if specs.is_empty() {
        return Err(ModelError::InvalidFormat(String::from(
            "vertex description cannot be empty",
        )));
    }
    Ok(VertexDescription::new(&specs))
}

fn read_ascii_mesh(tok: &mut Tokenizer<'_>) -> Result<CmodMesh, ModelError> {
    let vertex_desc = read_ascii_vertex_desc(tok)?;
    if tok.next_token() != TokenType::Name || tok.name_value() != Some("vertices") {
        return Err(ModelError::InvalidFormat(format!(
            "line {}: expected 'vertices'",
            tok.line_number()
        )));
    }
    let vertex_count = read_ascii_u32(tok)?;
    let vcount_usize = usize::try_from(vertex_count).unwrap_or(usize::MAX);
    if vcount_usize > MAX_CMOD_VERTICES {
        return Err(ModelError::ResourceLimitExceeded {
            resource: "CMOD vertices",
            count: vcount_usize,
            limit: MAX_CMOD_VERTICES,
        });
    }

    let total_words = vcount_usize
        .checked_mul(vertex_desc.stride_words())
        .ok_or_else(|| ModelError::InvalidFormat(String::from("vertex buffer size overflow")))?;
    let mut vertex_data = Vec::with_capacity(total_words);
    for _ in 0..vcount_usize {
        for attr in vertex_desc.attributes() {
            match attr.format {
                VertexAttributeFormat::UByte4 => {
                    let bytes = [
                        read_ascii_u8(tok)?,
                        read_ascii_u8(tok)?,
                        read_ascii_u8(tok)?,
                        read_ascii_u8(tok)?,
                    ];
                    vertex_data.push(u32::from_le_bytes(bytes));
                }
                fmt => {
                    for _ in 0..fmt.size_words() {
                        vertex_data.push(read_ascii_f32(tok)?.to_bits());
                    }
                }
            }
        }
    }

    let mut groups = Vec::new();
    loop {
        if tok.next_token() != TokenType::Name {
            return Err(ModelError::InvalidFormat(format!(
                "line {}: expected primitive group or 'end_mesh'",
                tok.line_number()
            )));
        }
        let kw = tok.name_value().unwrap_or("").to_owned();
        if kw == "end_mesh" {
            break;
        }
        groups.push(read_ascii_primitive_group(
            tok,
            &kw,
            vertex_count,
            vcount_usize,
        )?);
    }

    Ok(CmodMesh {
        vertex_desc,
        vertex_count,
        vertex_data,
        groups,
    })
}

fn read_ascii_primitive_group(
    tok: &mut Tokenizer<'_>,
    kw: &str,
    vertex_count: u32,
    vcount_usize: usize,
) -> Result<PrimitiveGroup, ModelError> {
    let prim = PrimitiveGroupType::parse_ascii(kw).ok_or_else(|| {
        ModelError::InvalidFormat(format!(
            "line {}: unknown primitive group '{kw}'",
            tok.line_number()
        ))
    })?;
    if tok.next_token() != TokenType::Number {
        return Err(ModelError::InvalidFormat(format!(
            "line {}: expected material index",
            tok.line_number()
        )));
    }
    let mat_raw = tok.number_i64().ok_or_else(|| {
        ModelError::InvalidFormat(format!("line {}: bad material index", tok.line_number()))
    })?;
    let material_index = if mat_raw == -1 {
        u32::MAX
    } else {
        u32::try_from(mat_raw).map_err(|_| {
            ModelError::InvalidFormat(format!(
                "line {}: invalid material index {mat_raw}",
                tok.line_number()
            ))
        })?
    };

    let index_count = usize::try_from(read_ascii_u32(tok)?).unwrap_or(usize::MAX);
    if index_count > MAX_CMOD_INDICES {
        return Err(ModelError::ResourceLimitExceeded {
            resource: "CMOD primitive indices",
            count: index_count,
            limit: MAX_CMOD_INDICES,
        });
    }
    let mut indices = Vec::with_capacity(index_count);
    for i in 0..index_count {
        let idx = read_ascii_u32(tok)?;
        if idx >= vertex_count {
            return Err(ModelError::IndexOutOfBounds {
                face: i,
                index: usize::try_from(idx).unwrap_or(usize::MAX),
                vertex_count: vcount_usize,
            });
        }
        indices.push(idx);
    }
    Ok(PrimitiveGroup {
        prim,
        material_index,
        indices,
    })
}

// ============================================================================
// ASCII & Binary CMOD writers
// ============================================================================

/// Serialize a [`CmodModel`] to ASCII `#celmodel__ascii` text.
#[must_use]
pub fn write_cmod_ascii(model: &CmodModel) -> String {
    use std::fmt::Write as _;

    let mut out = String::from("#celmodel__ascii\n\n");
    for mat in &model.materials {
        write_ascii_material(&mut out, mat);
        out.push('\n');
    }
    for mesh in &model.meshes {
        write_ascii_mesh(&mut out, mesh);
        out.push('\n');
    }
    let _ = write!(&mut out, "");
    out
}

fn write_ascii_material(out: &mut String, mat: &CmodMaterial) {
    use std::fmt::Write as _;

    out.push_str("material\n");
    if !mat.diffuse.is_default_black() {
        let _ = writeln!(
            out,
            "diffuse {} {} {}",
            mat.diffuse.r, mat.diffuse.g, mat.diffuse.b
        );
    }
    if !mat.emissive.is_default_black() {
        let _ = writeln!(
            out,
            "emissive {} {} {}",
            mat.emissive.r, mat.emissive.g, mat.emissive.b
        );
    }
    if !mat.specular.is_default_black() {
        let _ = writeln!(
            out,
            "specular {} {} {}",
            mat.specular.r, mat.specular.g, mat.specular.b
        );
    }
    if (mat.specular_power - 1.0).abs() > 0.0 {
        let _ = writeln!(out, "specpower {}", mat.specular_power);
    }
    if (mat.opacity - 1.0).abs() > 0.0 {
        let _ = writeln!(out, "opacity {}", mat.opacity);
    }
    if mat.blend != BlendMode::Normal {
        let _ = writeln!(out, "blend {}", mat.blend.as_ascii());
    }
    for sem in TextureSemantic::ALL {
        if let Some(path) = mat.map(sem) {
            let _ = writeln!(out, "{} \"{path}\"", sem.as_ascii());
        }
    }
    out.push_str("end_material\n");
}

fn write_ascii_mesh(out: &mut String, mesh: &CmodMesh) {
    use std::fmt::Write as _;

    out.push_str("mesh\n\nvertexdesc\n");
    for attr in mesh.vertex_desc.attributes() {
        let _ = writeln!(
            out,
            "{} {}",
            attr.semantic.as_ascii(),
            attr.format.as_ascii()
        );
    }
    out.push_str("end_vertexdesc\n\n");

    let _ = writeln!(out, "vertices {}", mesh.vertex_count);
    let stride = mesh.vertex_desc.stride_words();
    let vcount = usize::try_from(mesh.vertex_count).unwrap_or(0);
    for v in 0..vcount {
        let base = v * stride;
        let mut first = true;
        for attr in mesh.vertex_desc.attributes() {
            if !first {
                out.push(' ');
            }
            first = false;
            let pos = base + attr.offset_words;
            match attr.format {
                VertexAttributeFormat::UByte4 => {
                    let b = mesh.vertex_data[pos].to_le_bytes();
                    let _ = write!(out, "{} {} {} {}", b[0], b[1], b[2], b[3]);
                }
                fmt => {
                    for k in 0..fmt.size_words() {
                        if k > 0 {
                            out.push(' ');
                        }
                        let _ = write!(out, "{}", f32::from_bits(mesh.vertex_data[pos + k]));
                    }
                }
            }
        }
        out.push('\n');
    }
    out.push('\n');

    for group in &mesh.groups {
        if group.material_index == u32::MAX {
            let _ = writeln!(out, "{} -1 {}", group.prim.as_ascii(), group.indices.len());
        } else {
            let _ = writeln!(
                out,
                "{} {} {}",
                group.prim.as_ascii(),
                group.material_index,
                group.indices.len()
            );
        }
        for (i, &idx) in group.indices.iter().enumerate() {
            if i > 0 {
                out.push(if i % 12 == 0 { '\n' } else { ' ' });
            }
            let _ = write!(out, "{idx}");
        }
        out.push_str("\n\n");
    }
    out.push_str("end_mesh\n");
}

/// Serialize a [`CmodModel`] to binary `#celmodel_binary` bytes.
///
/// # Errors
/// Returns [`ModelError::ResourceLimitExceeded`] if any texture filename exceeds `i16::MAX` bytes.
pub fn write_cmod_binary(model: &CmodModel) -> Result<Vec<u8>, ModelError> {
    let mut w = BinaryWriter::new();
    w.write_bytes(CMOD_HEADER_BINARY);

    for mat in &model.materials {
        write_binary_material(&mut w, mat)?;
    }
    for mesh in &model.meshes {
        write_binary_mesh(&mut w, mesh)?;
    }
    Ok(w.into_inner())
}

fn write_le_i16(w: &mut BinaryWriter, v: i16) {
    w.write_bytes(&v.to_le_bytes());
}

fn write_binary_color(w: &mut BinaryWriter, c: CmodColor) {
    write_le_i16(w, TYPE_COLOR);
    w.write_le_f32(c.r);
    w.write_le_f32(c.g);
    w.write_le_f32(c.b);
}

fn write_binary_float1(w: &mut BinaryWriter, f: f32) {
    write_le_i16(w, TYPE_FLOAT1);
    w.write_le_f32(f);
}

fn write_binary_string(w: &mut BinaryWriter, s: &str) -> Result<(), ModelError> {
    let len = i16::try_from(s.len()).map_err(|_| ModelError::ResourceLimitExceeded {
        resource: "CMOD string length",
        count: s.len(),
        limit: usize::try_from(i16::MAX).unwrap_or(32767),
    })?;
    write_le_i16(w, TYPE_STRING);
    write_le_i16(w, len);
    w.write_bytes(s.as_bytes());
    Ok(())
}

fn write_binary_material(w: &mut BinaryWriter, mat: &CmodMaterial) -> Result<(), ModelError> {
    write_le_i16(w, TOK_MATERIAL);
    if !mat.diffuse.is_default_black() {
        write_le_i16(w, TOK_DIFFUSE);
        write_binary_color(w, mat.diffuse);
    }
    if !mat.emissive.is_default_black() {
        write_le_i16(w, TOK_EMISSIVE);
        write_binary_color(w, mat.emissive);
    }
    if !mat.specular.is_default_black() {
        write_le_i16(w, TOK_SPECULAR);
        write_binary_color(w, mat.specular);
    }
    if (mat.specular_power - 1.0).abs() > 0.0 {
        write_le_i16(w, TOK_SPEC_POWER);
        write_binary_float1(w, mat.specular_power);
    }
    if (mat.opacity - 1.0).abs() > 0.0 {
        write_le_i16(w, TOK_OPACITY);
        write_binary_float1(w, mat.opacity);
    }
    if mat.blend != BlendMode::Normal {
        write_le_i16(w, TOK_BLEND);
        write_le_i16(w, mat.blend as i16);
    }
    for sem in TextureSemantic::ALL {
        if let Some(path) = mat.map(sem) {
            write_le_i16(w, TOK_TEXTURE);
            write_le_i16(w, sem as i16);
            write_binary_string(w, path)?;
        }
    }
    write_le_i16(w, TOK_END_MATERIAL);
    Ok(())
}

fn write_binary_mesh(w: &mut BinaryWriter, mesh: &CmodMesh) -> Result<(), ModelError> {
    write_le_i16(w, TOK_MESH);
    write_le_i16(w, TOK_VERTEX_DESC);
    for attr in mesh.vertex_desc.attributes() {
        write_le_i16(w, attr.semantic as i16);
        write_le_i16(w, attr.format as i16);
    }
    write_le_i16(w, TOK_END_VERTEX_DESC);

    write_le_i16(w, TOK_VERTICES);
    w.write_le_u32(mesh.vertex_count);
    for &word in &mesh.vertex_data {
        w.write_le_u32(word);
    }

    for group in &mesh.groups {
        write_le_i16(w, group.prim as i16);
        w.write_le_u32(group.material_index);
        let idx_len =
            u32::try_from(group.indices.len()).map_err(|_| ModelError::ResourceLimitExceeded {
                resource: "CMOD group index count",
                count: group.indices.len(),
                limit: usize::try_from(u32::MAX).unwrap_or(usize::MAX),
            })?;
        w.write_le_u32(idx_len);
        for &idx in &group.indices {
            w.write_le_u32(idx);
        }
    }
    write_le_i16(w, TOK_END_MESH);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrips_ascii_and_binary_with_all_attributes() -> Result<(), String> {
        let ascii = r#"#celmodel__ascii

material
diffuse 0.25 0.5 0.75
specular 1 1 1
specpower 32
opacity 0.5
blend add
texture0 "diffuse.png"
normalmap "normal.png"
end_material

mesh
vertexdesc
position f3
color0 ub4
texcoord0 f2
pointsize f1
end_vertexdesc
vertices 3
0 0 0 255 128 64 255 0 0 2.5
1 0 0 10 20 30 40 1 0 1.0
0 1 0 0 0 0 255 0 1 3.0
trilist 0 3
0 1 2
sprites -1 1
1
end_mesh
"#;
        let model1 = load_cmod(ascii.as_bytes()).map_err(|e| e.to_string())?;
        assert_eq!(model1.materials.len(), 1);
        assert_eq!(model1.materials[0].blend, BlendMode::Additive);
        assert!(TextureSemantic::NormalMap.is_linear());
        assert!(!TextureSemantic::DiffuseMap.is_linear());

        let bin1 = write_cmod_binary(&model1).map_err(|e| e.to_string())?;
        let model2 = load_cmod_binary(&bin1).map_err(|e| e.to_string())?;
        let ascii2 = write_cmod_ascii(&model2);
        let model3 = load_cmod_ascii(&ascii2).map_err(|e| e.to_string())?;
        let bin2 = write_cmod_binary(&model3).map_err(|e| e.to_string())?;
        assert_eq!(bin1, bin2);
        Ok(())
    }

    #[test]
    fn rejects_out_of_range_indices_and_bad_headers() {
        assert!(load_cmod(b"short").is_err());
        assert!(load_cmod(b"not_a_cmod_file!").is_err());
        let bad_idx = "#celmodel__ascii\nmesh\nvertexdesc\nposition f3\nend_vertexdesc\nvertices 2\n0 0 0\n1 0 0\ntrilist 0 3\n0 1 5\nend_mesh\n";
        assert!(matches!(
            load_cmod_ascii(bad_idx),
            Err(ModelError::IndexOutOfBounds {
                face: 2,
                index: 5,
                vertex_count: 2
            })
        ));
    }
}
