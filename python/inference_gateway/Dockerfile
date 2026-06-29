FROM python:3.11-slim

WORKDIR /app

# 编译 llama-cpp-python 可能需要
RUN apt-get update && apt-get install -y --no-install-recommends \
        build-essential \
        cmake \
        git \
        curl \
    && rm -rf /var/lib/apt/lists/*

COPY pyproject.toml ./
COPY src ./src

# 默认只装 llamacpp 后端；如需 vllm/transformers 请修改
RUN pip install --no-cache-dir -e ".[llamacpp]"

EXPOSE 11435

ENV AIRUNNING_HOST=0.0.0.0 \
    AIRUNNING_PORT=11435

CMD ["python", "-m", "uvicorn", "inference_gateway.server:app", "--host", "0.0.0.0", "--port", "11435"]
