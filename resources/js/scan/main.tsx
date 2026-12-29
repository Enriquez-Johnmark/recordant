import '../../css/app.css';
import { createRoot } from 'react-dom/client';
import { ScanPaper } from './scan-paper';

const root = document.getElementById('scan');
if (root) createRoot(root).render(<ScanPaper />);
