pub const POOL_LIMITS: [(&str, f64, f64); 8] = [
    ("sans-prose", 0.000017, 0.00002),
    ("mono-code", 0.000005, 0.000033),
    ("emoji", 0.0, 0.0),
    ("borders-fills", 0.00025, 0.001),
    ("markdown", 0.000011, 0.000075),
    ("comment", 0.000056, 0.00033),
    ("thread", 0.000029, 0.00037),
    ("review", 0.000045, 0.00033),
];
pub const CAPTURE_LIMIT: f64 = 0.003;
pub const TOLERANCE: u8 = 8;
pub const STRICT_TOLERANCE: u8 = 2;
pub const LINE_WIDTH: f32 = 4.0 / 64.0;
pub const BLOCK_EDGE: f32 = 0.5;
pub const SURFACE_HEIGHT: f32 = 1.0;
pub const MASKED_SHARE: f32 = 0.05;
pub const COPY_BUTTON_PAINT: f64 = 0.0;
