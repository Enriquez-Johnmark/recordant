// The Filipino words (W15.9, D-253), which only a page in Filipino loads,
// before everything else.
import answers from '../filipino/answers.json';
import words from '../filipino/words.json';

Object.assign(globalThis, { recordantWords: words, recordantAnswers: answers });
