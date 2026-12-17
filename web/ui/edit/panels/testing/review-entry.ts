import { mount } from 'svelte';
import '../../../tokens.css';
import Review from './Review.svelte';
import CompactReview from './CompactReview.svelte';
mount(new URLSearchParams(location.search).get('state')==='compact'?CompactReview:Review,{target:document.getElementById('review')!});
