import {Gabarit} from '../composants/Gabarit';

/** Texte obligatoire saisi au back-office, sans mise en forme. */
export default function Texte({titre, texte}: {titre: string; texte: string}) {
  return (
    <Gabarit titre={titre}>
      <p className="texte-long">{texte}</p>
    </Gabarit>
  );
}
