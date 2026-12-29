"""Makes the model that serve.py uses (W14.18, D-246) from the one its
publisher gives out: the same with whole numbers of 8 bits in place of
fractions of 32, a quarter of the size and four times as fast. In our
benchmark it finds nearly as much (R26).

It reads /in/model.onnx and what lies beside it, and writes /out/model.onnx.
"""

import onnxruntime
from onnxruntime.quantization import QuantType, quantize_dynamic

onnxruntime.disable_telemetry_events()

quantize_dynamic(
    "/in/model.onnx",
    "/out/model.onnx",
    op_types_to_quantize=["MatMul", "Gather"],
    per_channel=True,
    weight_type=QuantType.QInt8,
    extra_options={"MatMulConstBOnly": True},
)
