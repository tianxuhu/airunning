"""命令行入口。"""

import os

import uvicorn


def run() -> None:
    """启动 uvicorn。"""
    uvicorn.run(
        "inference_gateway.server:app",
        host=os.getenv("AIRUNNING_HOST", "127.0.0.1"),
        port=int(os.getenv("AIRUNNING_PORT", "11435")),
        log_level=os.getenv("AIRUNNING_LOG_LEVEL", "info"),
        reload=False,
    )


if __name__ == "__main__":
    run()
