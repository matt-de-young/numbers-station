# Numbers Station

This service is a gRPC random number generator inspired by radio [Numbers Stations](https://en.wikipedia.org/wiki/Numbers_station). It was created only as a coding exercise & while this might be of use for multiple clients to have a time stable source of randomness, I can't think of any use cases for that. 

Once created, a station will stream a new random number every second. Stations can be created with a random or selected seed value, two stations with the same seed will always stream the same values. Once a station is created, the seed is secret. 

## Running

```sh
cd numbers-service
cargo run
```

The service listens on `[::1]:50051` and serves `numbers.v1.NumbersService`, gRPC health checks (`grpc.health.v1.Health`) and server reflection, so tools like `grpcurl` work without the proto files:

```sh
grpcurl -plaintext -d '{"seed": 42}' '[::1]:50051' numbers.v1.NumbersService/CreateStation
grpcurl -plaintext -d '{"station_id": <id>}' '[::1]:50051' numbers.v1.NumbersService/StreamStation
```

Seeds must be non-negative. A listener that falls more than 16 numbers behind has its stream ended with `RESOURCE_EXHAUSTED`, rather than silently skipping numbers.

On SIGTERM or Ctrl-C the service stops accepting connections, sends `NOT_SERVING` to existing health watchers, and ends open station streams with `UNAVAILABLE`. Other in-flight requests get 10 seconds to finish.

### Configuration

| Variable | Default | Meaning |
| --- | --- | --- |
| `NUMBERS_ADDRESS` | `[::1]:50051` | Address to listen on |
| `NUMBERS_MAX_STATIONS` | `100` | Maximum number of stations at once |
| `NUMBERS_CLEANUP_INTERVAL_SECS` | `60` | How often to remove inactive stations |
| `NUMBERS_INACTIVE_THRESHOLD_SECS` | `3600` | How long a station with no listeners is kept |
| `RUST_LOG` | `info` | Log filter, e.g. `numbers_service=debug` |

## Running in Kubernetes

The `Dockerfile` builds a small distroless image, and `deploy/k8s` holds a Kustomize setup for a local cluster: a `numbers-station` namespace with one Deployment and a ClusterIP Service. Kubernetes' built-in gRPC probes use the health service.

Build the image from the repository root:

```sh
docker build -t numbers-service:dev .
```

Make the image available to the cluster:

| Cluster | Command |
| --- | --- |
| OrbStack, Docker Desktop | Nothing to do: the cluster uses the local Docker images |
| kind | `kind load docker-image numbers-service:dev` |
| k3d | `k3d image import numbers-service:dev` |
| minikube | `minikube image load numbers-service:dev` |

Deploy, then forward the port to reach it:

```sh
kubectl apply -k deploy/k8s
kubectl -n numbers-station rollout status deploy/numbers-service
kubectl -n numbers-station port-forward svc/numbers-service 50051:50051
grpcurl -plaintext -d '{"seed": 42}' localhost:50051 numbers.v1.NumbersService/CreateStation
```

After rebuilding the image with the same tag, run `kubectl -n numbers-station rollout restart deploy/numbers-service` (after loading it again, for kind, k3d and minikube). Remove everything with `kubectl delete -k deploy/k8s`.

Stations are kept in memory, so the Deployment runs a single replica and stations are lost when the pod restarts. Running more replicas would give each pod its own stations.

## Testing

```sh
cd numbers-service
cargo test
```

Unit tests live next to the code. `tests/grpc.rs` runs the real server on a local port and calls it with the generated client.

## Protobuf

The API is defined in `proto/` and managed with [Buf](https://buf.build). The Rust code and the reflection descriptor set are generated from it at build time by `numbers-service/build.rs`, using [`protox`](https://github.com/andrewhickman/protox) (a protobuf compiler written in Rust), so building the service needs neither `buf` nor `protoc`, and no generated code is committed.

Use buf **1.76.0**, the version CI pins (`BUF_VERSION` in `.github/workflows/buf.yml`). After changing a `.proto` file:

```sh
buf format -w
buf lint
buf breaking --against '.git#branch=main'
```

## TODOS:
- [ ] Telemetry
- [x] Logging
- [x] Add a "current listeners" count to the station info
- [x] Automatically close stations after 1 hour of no listeners
- [x] Limit number of active stations
- [x] Use Buf to manage protobuf
- [x] Unit Tests
- [x] Containerize
- [ ] Deploy
- [ ] CD
- [ ] Actual README
- [x] Server Reflection
- [x] Health Check
- [x] Refactor into multiple files
