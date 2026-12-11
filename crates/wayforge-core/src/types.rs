use serde::{Deserialize, Serialize};

/// Compact 32-bit internal vertex identifier indexing into `CsrGraph` node arrays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[repr(transparent)]
pub struct NodeId(pub u32);

impl NodeId {
    /// Sentinel value representing the absence of a node or parent edge.
    pub const INVALID: u32 = u32::MAX;

    /// Returns the raw zero-based index as `usize`.
    #[inline]
    pub const fn index(self) -> usize {
        self.0 as usize
    }
}

/// WGS84 geographic coordinate in decimal degrees.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Coord {
    /// Latitude in decimal degrees `[-90.0, 90.0]`.
    pub lat: f64,
    /// Longitude in decimal degrees `[-180.0, 180.0]`.
    pub lon: f64,
}

impl Coord {
    /// Creates a new coordinate from latitude and longitude in decimal degrees.
    #[inline]
    pub const fn new(lat: f64, lon: f64) -> Self {
        Self { lat, lon }
    }

    /// Returns true if both latitude and longitude are finite and within WGS84 bounds.
    #[inline]
    pub fn is_valid(self) -> bool {
        self.lat.is_finite()
            && self.lon.is_finite()
            && (-90.0..=90.0).contains(&self.lat)
            && (-180.0..=180.0).contains(&self.lon)
    }
}

/// Axis-aligned geographic bounding box.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BoundingBox {
    pub min_lat: f64,
    pub min_lon: f64,
    pub max_lat: f64,
    pub max_lon: f64,
}

impl BoundingBox {
    /// Empty inverted bounding box ready for incremental expansion.
    pub const EMPTY: Self = Self {
        min_lat: f64::INFINITY,
        min_lon: f64::INFINITY,
        max_lat: f64::NEG_INFINITY,
        max_lon: f64::NEG_INFINITY,
    };

    /// Expands this bounding box to include `coord`.
    #[inline]
    pub fn expand(&mut self, coord: Coord) {
        if coord.lat < self.min_lat {
            self.min_lat = coord.lat;
        }
        if coord.lat > self.max_lat {
            self.max_lat = coord.lat;
        }
        if coord.lon < self.min_lon {
            self.min_lon = coord.lon;
        }
        if coord.lon > self.max_lon {
            self.max_lon = coord.lon;
        }
    }

    /// Returns the geometric center of the bounding box.
    #[inline]
    pub fn center(self) -> Coord {
        Coord {
            lat: 0.5 * (self.min_lat + self.max_lat),
            lon: 0.5 * (self.min_lon + self.max_lon),
        }
    }

    /// Returns true if the bounding box has been populated with at least one finite point.
    #[inline]
    pub fn is_valid(self) -> bool {
        self.min_lat.is_finite()
            && self.min_lon.is_finite()
            && self.max_lat.is_finite()
            && self.max_lon.is_finite()
    }
}

/// Road hierarchy classification aligned with OpenStreetMap `highway` tags.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum RoadClass {
    Motorway = 0,
    Trunk = 1,
    Primary = 2,
    Secondary = 3,
    Tertiary = 4,
    Residential = 5,
    Service = 6,
}

impl RoadClass {
    /// Default free-flow speed in km/h when explicit `maxspeed` metadata is absent.
    #[inline]
    pub const fn default_speed_kmh(self) -> f32 {
        match self {
            Self::Motorway => 110.0,
            Self::Trunk => 90.0,
            Self::Primary => 70.0,
            Self::Secondary => 55.0,
            Self::Tertiary => 45.0,
            Self::Residential => 30.0,
            Self::Service => 20.0,
        }
    }

    /// Canonical lowercase string representation.
    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Motorway => "motorway",
            Self::Trunk => "trunk",
            Self::Primary => "primary",
            Self::Secondary => "secondary",
            Self::Tertiary => "tertiary",
            Self::Residential => "residential",
            Self::Service => "service",
        }
    }

    /// Priority rank (lower is higher-capacity arterial) for preview edge sampling.
    #[inline]
    pub const fn tier_rank(self) -> u8 {
        self as u8
    }
}

/// Vertex metadata stored contiguously in `CsrGraph`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct NodeRecord {
    pub id: NodeId,
    pub osm_id: i64,
    pub coord: Coord,
}

/// Compact directed edge payload stored in forward CSR adjacency order.
///
/// Storing `source` alongside `target` lets both forward and backward searches
/// reconstruct paths directly from CSR edge indices without auxiliary maps.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct EdgeData {
    pub source: u32,
    pub target: u32,
    pub distance_m: f32,
    pub max_speed_kmh: f32,
    pub road_class: RoadClass,
    pub traffic_factor: f32,
    pub oneway: bool,
}

impl EdgeData {
    /// Free-flow travel time along this directed edge in seconds.
    #[inline]
    pub fn free_flow_time_s(&self) -> f64 {
        let speed_mps = (self.max_speed_kmh.max(1.0) as f64) / 3.6;
        (self.distance_m.max(0.0) as f64) / speed_mps
    }
}

/// Named origin-destination route preset shipped with synthetic or ingested graphs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PresetRoute {
    pub id: String,
    pub name: String,
    pub description: String,
    pub source_node: NodeId,
    pub target_node: NodeId,
    pub start: Coord,
    pub end: Coord,
}
