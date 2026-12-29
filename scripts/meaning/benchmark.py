#!/usr/bin/env python3
"""Which model finds a Fact by what a question means (RS-07, OQ-041)?

Asks every question of questions.json of each model and of a search by words
alone, and says how often the right Fact came first and among the first five.
Nothing here is part of the app. It fetches the models from Hugging Face, so
run it in an environment of its own:

    python3 -m venv v && v/bin/pip install onnxruntime 'tokenizers<1' huggingface_hub numpy
    v/bin/python scripts/meaning/benchmark.py report.md [model ...]
"""

import collections
import json
import math
import pathlib
import re
import sys
import time

import numpy
import onnxruntime
from huggingface_hub import hf_hub_download
from tokenizers import Tokenizer

HERE = pathlib.Path(__file__).parent

# (repository, the model's file, its tokenizer, before a question, before a
# Fact, how the numbers of the words become those of the text)
MODELS = {
    "e5-small": ("intfloat/multilingual-e5-small", "onnx/model.onnx", "onnx/tokenizer.json", "query: ", "passage: ", "mean"),
    "e5-small, 8 bits": ("intfloat/multilingual-e5-small", "onnx/model_qint8_avx512_vnni.onnx", "onnx/tokenizer.json", "query: ", "passage: ", "mean"),
    "e5-base, 8 bits": ("intfloat/multilingual-e5-base", "onnx/model_qint8_avx512_vnni.onnx", "onnx/tokenizer.json", "query: ", "passage: ", "mean"),
    "MiniLM-L12": ("sentence-transformers/paraphrase-multilingual-MiniLM-L12-v2", "onnx/model.onnx", "tokenizer.json", "", "", "mean"),
    "granite-107m": ("ibm-granite/granite-embedding-107m-multilingual", "model.onnx", "tokenizer.json", "", "", "first"),
    "gte-base, 8 bits": ("onnx-community/gte-multilingual-base", "onnx/model_int8.onnx", "tokenizer.json", "", "", "first"),
    "arctic-m-v2, 8 bits": ("Snowflake/snowflake-arctic-embed-m-v2.0", "onnx/model_int8.onnx", "tokenizer.json", "query: ", "", "first"),
    "bge-m3": ("BAAI/bge-m3", "onnx/model.onnx", "onnx/tokenizer.json", "", "", "first"),
}


def facts(data):
    """Every Fact as (record, name, value), the ones asked for first."""
    found = [(record, name, value) for record, said in data["records"].items() for name, value in said.items()]
    others = data["others"]
    for name in others["names"]:
        for kind in others["kinds"]:
            found += [(f"{name} {kind}", fact, value) for fact, value in others["facts"].items()]
    return found


class Model:
    def __init__(self, repository, file, tokenizer, before_question, before_fact, how):
        if repository == "BAAI/bge-m3":
            hf_hub_download(repository, "onnx/model.onnx_data")
        options = onnxruntime.SessionOptions()
        options.intra_op_num_threads = 2
        self.session = onnxruntime.InferenceSession(hf_hub_download(repository, file), options, providers=["CPUExecutionProvider"])
        self.tokenizer = Tokenizer.from_file(hf_hub_download(repository, tokenizer))
        self.tokenizer.enable_truncation(256)
        self.tokenizer.enable_padding()
        self.before = {"question": before_question, "fact": before_fact}
        self.how = how

    def numbers(self, texts, kind):
        rows = []
        for start in range(0, len(texts), 32):
            read = self.tokenizer.encode_batch([self.before[kind] + text for text in texts[start : start + 32]])
            given = {
                "input_ids": numpy.array([one.ids for one in read], dtype=numpy.int64),
                "attention_mask": numpy.array([one.attention_mask for one in read], dtype=numpy.int64),
                "token_type_ids": numpy.array([one.type_ids for one in read], dtype=numpy.int64),
            }
            wanted = {one.name for one in self.session.get_inputs()}
            names = [one.name for one in self.session.get_outputs()]
            out = dict(zip(names, self.session.run(None, {name: value for name, value in given.items() if name in wanted})))
            words = next(value for value in out.values() if value.ndim == 3)
            if self.how == "first":
                rows.append(words[:, 0])
            else:
                mask = given["attention_mask"][:, :, None]
                rows.append((words * mask).sum(1) / mask.sum(1))
        all_rows = numpy.concatenate(rows).astype(numpy.float32)
        return all_rows / numpy.linalg.norm(all_rows, axis=1, keepdims=True)


class Words:
    """A search by words as the app's: the beginnings of words, and the
    Filipino and English words of src/search/meanings.rs that find each other.
    Any of them may be missing, for a question has many that no Fact has."""

    def __init__(self, texts):
        source = (HERE.parent.parent / "src/search/meanings.rs").read_text()
        self.same = collections.defaultdict(set)
        for left, right in re.findall(r"\(\s*&\[([^\]]*)\],\s*&\[([^\]]*)\],?\s*\)", source):
            left, right = re.findall(r'"([^"]+)"', left), re.findall(r'"([^"]+)"', right)
            for one in left:
                self.same[one] |= set(right)
            for one in right:
                self.same[one] |= set(left)
        self.texts = [self.split(text) for text in texts]

    @staticmethod
    def split(text):
        return re.findall(r"\w+", text.lower())

    def scores(self, question):
        total = numpy.zeros(len(self.texts))
        for word in set(self.split(question)):
            forms = {word} | self.same.get(word, set())
            if len(word) > 4 and word.endswith("s"):
                forms.add(word[:-1])
            there = numpy.array([any(one == form or (len(form) > 2 and one.startswith(form)) for one in text for form in forms) for text in self.texts])
            if there.any():
                total += there * math.log(1 + len(self.texts) / there.sum())
        return total


def merged(*scores):
    """By rank: what is high in either list is high in this one."""
    total = numpy.zeros(len(scores[0]))
    for score in scores:
        place = numpy.searchsorted(numpy.sort(-score), -score)
        total += numpy.where(score > 0, 1 / (60 + place), 0)
    return total


def chance(place, most):
    """How likely it is among the first `most`, when so many are above it and
    so many beside it."""
    above, beside = place
    return min(1, max(0, most - above) / (beside + 1))


def said(name, places, questions, took=""):
    """One line of the table."""
    cells = [name]
    for language in ("en", "fil", "mix", None):
        mine = [place for place, one in zip(places, questions) if language in (None, one[0])]
        cells.append(" / ".join(f"{100 * sum(chance(place, most) for place in mine) / len(mine):.0f} %" for most in (1, 5)))
    return f"| {' | '.join([*cells, took])} |"


def main():
    report, wanted = sys.argv[1], sys.argv[2:] or list(MODELS)
    data = json.loads((HERE / "questions.json").read_text())
    everything = facts(data)
    texts = [f"{record}: {name}: {value}" for record, name, value in everything]
    right = {(record, name): place for place, (record, name, _) in enumerate(everything)}
    questions = data["questions"]

    def places(score_of):
        found = []
        for number, (_, _, record, name) in enumerate(questions):
            score = score_of(number)
            mine = score[right[record, name]]
            found.append((int((score > mine).sum()), int((score == mine).sum()) - 1))
        return found

    words = Words(texts)
    by_words = [words.scores(one[1]) for one in questions]
    lines = [
        f"{len(everything)} Facts, {len(questions)} questions. First: how often the right Fact came first; then, among the first five.",
        "",
        "| Search | English | Filipino | Mixed | All | One question |",
        "|---|---|---|---|---|---|",
        said("words alone", places(lambda number: by_words[number]), questions),
    ]
    print(lines[-1], flush=True)
    for name in wanted:
        model = Model(*MODELS[name])
        kept = model.numbers(texts, "fact")
        model.numbers([questions[0][1]], "question")
        started = time.perf_counter()
        asked = numpy.concatenate([model.numbers([one[1]], "question") for one in questions])
        took = f"{1000 * (time.perf_counter() - started) / len(questions):.0f} ms, {kept.shape[1]} numbers"
        by_meaning = asked @ kept.T
        lines.append(said(name, places(lambda number: by_meaning[number]), questions, took))
        print(lines[-1], flush=True)
        lines.append(said(f"{name} and words", places(lambda number: merged(by_meaning[number], by_words[number])), questions))
        print(lines[-1], flush=True)
    pathlib.Path(report).write_text("\n".join(lines) + "\n")


if __name__ == "__main__":
    main()
