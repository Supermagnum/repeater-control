# Test flowgraph sources

Flowgraphs under this directory are adapted from public GNU Radio examples.
Hardware sources/sinks were replaced with ZMQ blocks, and `rx_freq` /
`tx_freq` variables were added for the repeater-control loader.

## NFM (2 m and 70 cm, RX and TX)

| File | Based on | Author | License |
|------|----------|--------|---------|
| `nfm/nfm_2m_rx.grc` | [argilo/sdr-examples](https://github.com/argilo/sdr-examples) NBFM path in `multi_tx.grc` / tutorial examples | Clayton Smith (argilo) | GPL-3.0 |
| `nfm/nfm_2m_tx.grc` | same | Clayton Smith (argilo) | GPL-3.0 |
| `nfm/nfm_70cm_rx.grc` | same | Clayton Smith (argilo) | GPL-3.0 |
| `nfm/nfm_70cm_tx.grc` | same | Clayton Smith (argilo) | GPL-3.0 |

Original repository: https://github.com/argilo/sdr-examples  
License file: `nfm/LICENSE` (GPL-3.0)

Adaptations for this project: ZMQ PUB/SUB audio and IQ endpoints instead of
SDR hardware; `rx_freq` / `tx_freq` variables; headless (no Qt GUI).

## M17 (2 m and 70 cm, RX and TX)

| File | Based on | Author | License |
|------|----------|--------|---------|
| `m17/m17_2m_rx.grc` | [M17-Project/gr-m17](https://github.com/M17-Project/gr-m17) `examples/` and [mobilinkd/m17-gnuradio](https://github.com/mobilinkd/m17-gnuradio) | M17 Project / Mobilinkd | GPL-3.0 |
| `m17/m17_2m_tx.grc` | same | M17 Project / Mobilinkd | GPL-3.0 |
| `m17/m17_70cm_rx.grc` | same | M17 Project / Mobilinkd | GPL-3.0 |
| `m17/m17_70cm_tx.grc` | same | M17 Project / Mobilinkd | GPL-3.0 |

License file: `m17/LICENSE` (GPL-3.0)

Adaptations: ZMQ instead of SDR hardware; `rx_freq` / `tx_freq`; simplified
modulator/demodulator chain suitable for loopback simulation. Full M17
encode/decode in CI uses gr-m17 when installed; the `.grc` files remain valid
templates with the required frequency variables.

## Packet (reference only)

Packet protocol examples from https://github.com/Supermagnum/gr-packet-protocols
informed the ZMQ framing conventions used for digital payload relay tests.
No packet `.grc` files are required by the current simulation issue checklist.
