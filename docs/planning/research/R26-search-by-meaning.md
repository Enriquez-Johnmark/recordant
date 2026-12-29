# R26: Which model finds a Fact by what a question means

**Question (RS-07, OQ-041):** which embedding model, run on our own servers, finds the right Fact for a question in English, Filipino or a mix of both, and what does it need?
**Measured:** 2026-12-29, on 4 cores of a cloud machine, each model with 2 of them. The program and its questions are in `scripts/meaning/`; anyone can run it again.

**Limits**

- The Facts and the questions are **made up by us**, not taken from clients: 79 Facts of 12 records that are asked for, among 960 of 96 other records with the same kinds of Facts. Real questions will differ. 35 questions in each language are too few to tell models apart that are a few points from each other.
- One Fact is right for each question, though a person might be content with another.
- Whoever wrote the questions knows the Facts. We tried to use other words than the Facts do ("fine if Tower B is late" for "Penalty for each day of delay").

## What was measured

Each cell says how often the right Fact came **first**, and how often it was **among the first five**. A tie counts by chance.

| Search | English | Filipino | Mixed | All | One question | Licence |
|---|---|---|---|---|---|---|
| Words alone, with our list of Filipino and English words | 24 % / 68 % | 32 % / 74 % | 77 % / 94 % | 44 % / 79 % | | |
| multilingual-e5-small, 8 bits (118 MB) | 66 % / 91 % | 77 % / 91 % | 71 % / 97 % | 71 % / 93 % | 4 ms | MIT |
| multilingual-e5-base, 8 bits (279 MB) | 63 % / 91 % | 77 % / 94 % | 80 % / 91 % | 73 % / 92 % | 8 ms | MIT |
| paraphrase-multilingual-MiniLM-L12-v2 (470 MB) | 80 % / 97 % | 23 % / 60 % | 46 % / 89 % | 50 % / 82 % | 7 ms | Apache 2.0 |
| granite-embedding-107m-multilingual (428 MB) | 77 % / 97 % | 46 % / 80 % | 69 % / 94 % | 64 % / 90 % | 3 ms | Apache 2.0 |
| gte-multilingual-base, 8 bits (340 MB) | 71 % / 97 % | 60 % / 94 % | 74 % / 91 % | 69 % / 94 % | 12 ms | Apache 2.0 |
| snowflake-arctic-embed-m-v2.0, 8 bits (311 MB) | 91 % / 100 % | 54 % / 83 % | 89 % / 97 % | 78 % / 93 % | 12 ms | Apache 2.0 |
| **bge-m3** (2.3 GB) | 86 % / 97 % | 86 % / 100 % | 89 % / 97 % | **87 % / 98 %** | 130 ms | MIT |
| **bge-m3, 8 bits, made by us** (570 MB) | 80 % / 97 % | 86 % / 100 % | 89 % / 97 % | **85 % / 98 %** | 32 ms | MIT |

The other measurements were taken while the machine was also at other work, so the times are upper limits. The 8-bit bge-m3 was measured alone and took 1.1 GB of memory.

**Words merged with meaning by rank** did not help: with bge-m3 the right Fact came first in 80 to 84 %, and among the first five as often. Words help where a model is weak, and for what has no meaning: numbers, codes, a TIN. How they are merged is decided when it is built (W14.18).

## What it says

1. **bge-m3 in 8 bits is the one to use** (D-246): the best in Filipino by far, nearly as good as the full model, quick enough while someone waits, and free to use and change (MIT).
2. **If memory is short, multilingual-e5-small** is the next choice: a tenth of the size, and 93 % among the first five.
3. Search by meaning is worth it: words alone show the right Fact among the first five in 79 %, this in 98 %.
4. Not tried: EmbeddingGemma, whose licence has terms of its own; models that only run at a company outside, since no text leaves our servers (D-130).

## Sources

The models’ own pages, each read on 2026-12-29 for its licence and files:

- https://huggingface.co/BAAI/bge-m3 (revision `5617a9f61b028005a4858fdac845db406aefb181`)
- https://huggingface.co/intfloat/multilingual-e5-small and https://huggingface.co/intfloat/multilingual-e5-base
- https://huggingface.co/sentence-transformers/paraphrase-multilingual-MiniLM-L12-v2
- https://huggingface.co/ibm-granite/granite-embedding-107m-multilingual
- https://huggingface.co/Alibaba-NLP/gte-multilingual-base, in the form of https://huggingface.co/onnx-community/gte-multilingual-base
- https://huggingface.co/Snowflake/snowflake-arctic-embed-m-v2.0
