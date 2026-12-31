pub const POOL_LIMITS: [(&str, f64); 8] = [
    ("sans-prose", 0.000084),
    ("mono-code", 0.00005),
    ("emoji", 0.000039),
    ("borders-fills", 0.00025),
    ("markdown", 0.000048),
    ("comment", 0.000083),
    ("thread", 0.000042),
    ("review", 0.000056),
];
pub const CAPTURE_LIMIT: f64 = 0.003;
pub const TOLERANCE: u8 = 8;
pub const STRICT_TOLERANCE: u8 = 2;
pub const LINE_WIDTH: f32 = 4.0 / 64.0;
pub const BLOCK_EDGE: f32 = 0.5;
pub const SURFACE_HEIGHT: f32 = 1.0;
pub const MASKED_SHARE: f32 = 0.05;
pub const COPY_BUTTON_PAINT: f64 = 0.0;
