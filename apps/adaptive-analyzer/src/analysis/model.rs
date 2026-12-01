// define available models and configurations
pub const MODELS_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/models");

#[derive(Debug, Clone, Copy)]
pub struct ModelConfig {
    pub name: &'static str,
    pub filename: &'static str,
    pub input_size: usize,
}

pub const MODELS: &[ModelConfig] = &[
    ModelConfig {
        name: "yolo26n",
        filename: "yolo26n-objv1-150.onnx",
        input_size: 640,
    },
    ModelConfig {
        name: "yolo26s",
        filename: "yolo26s-objv1-150.onnx",
        input_size: 640,
    },
    ModelConfig {
        name: "yolo26m",
        filename: "yolo26m-objv1-150.onnx",
        input_size: 640,
    },
    ModelConfig {
        name: "yolo26l",
        filename: "yolo26l-objv1-150.onnx",
        input_size: 640,
    },
    ModelConfig {
        name: "yolo26x",
        filename: "yolo26x-objv1-150.onnx",
        input_size: 640,
    },
];